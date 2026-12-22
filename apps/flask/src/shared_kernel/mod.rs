//! Tipos que todos os contextos compartilham. Nenhuma regra de negócio aqui.
pub mod files;
pub mod theme;
pub mod time;

pub use files::{AppendFile, AtomicFile, ExportFile, LocalAppendFile, Preferences};

use std::any::Any;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::broadcast;

/// Debug session id; equals the IDE session id (a UUID in VS Code).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SessionId(pub String);

impl std::fmt::Display for SessionId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Reference to a Dart VM isolate (glossary: Isolate).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IsolateRef {
    pub id: String,
    pub name: String,
}

/// File + 1-based line and optional 1-based column to open in the editor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceLocation {
    pub uri: String, // `file:` or `package:`
    pub line: u32,
    pub column: Option<u32>,
}

/// Time port. Tests use a hand-written fake; timers use `tokio::time`,
/// which tests pause (`start_paused`).
pub trait Clock: Send + Sync {
    /// Milliseconds since the Unix epoch.
    fn now_ms(&self) -> i64;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        now_ms()
    }
}

pub fn now_ms() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

type Event = Arc<dyn Any + Send + Sync>;

/// In-memory bus; the only way bounded contexts talk to each other.
/// Each context publishes one event enum; subscribers downcast to it.
#[derive(Clone)]
pub struct EventBus(broadcast::Sender<Event>);

impl Default for EventBus {
    fn default() -> Self {
        Self(broadcast::channel(4096).0)
    }
}

impl EventBus {
    pub fn publish<T: Any + Send + Sync>(&self, event: T) {
        let _ = self.0.send(Arc::new(event)); // no subscriber is fine
    }

    pub fn subscribe(&self) -> Subscription {
        Subscription(self.0.subscribe())
    }
}

pub struct Subscription(broadcast::Receiver<Event>);

impl Subscription {
    /// Next event, in publish order; `None` when the bus is gone.
    pub async fn next(&mut self) -> Option<Event> {
        loop {
            match self.0.recv().await {
                Ok(e) => return Some(e),
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    }
}

/// Convenience for handlers: `if let Some(e) = as_event::<SessionEvent>(&ev)`.
pub fn as_event<T: Any>(e: &Event) -> Option<&T> {
    e.downcast_ref::<T>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn bus_delivers_in_order_and_downcasts() {
        let bus = EventBus::default();
        let mut sub = bus.subscribe();
        bus.publish(1_u32);
        bus.publish("x".to_string());
        let a = sub.next().await.unwrap();
        let b = sub.next().await.unwrap();
        assert_eq!(as_event::<u32>(&a), Some(&1));
        assert!(as_event::<u32>(&b).is_none());
        assert_eq!(as_event::<String>(&b).map(String::as_str), Some("x"));
    }
}
