//! Domínio da auditoria de acessibilidade (SPEC-0012). Rust puro: sem relógio, sem I/O.
use crate::shared_kernel::SessionId;
use std::collections::BTreeSet;

/// One node of the semantics tree; `rect` is `(left, top, right, bottom)` in logical pixels.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SemanticsNode {
    pub id: i64,
    pub rect: (f64, f64, f64, f64),
    pub label: String,
    pub value: String,
    pub hint: String,
    pub tooltip: String,
    pub actions: BTreeSet<String>,
    pub flags: BTreeSet<String>,
    pub children: Vec<SemanticsNode>,
}

impl SemanticsNode {
    /// Scale transforms are not applied (SPEC-0012 section 5).
    pub fn width(&self) -> f64 {
        self.rect.2 - self.rect.0
    }

    pub fn height(&self) -> f64 {
        self.rect.3 - self.rect.1
    }

    fn tappable(&self) -> bool {
        self.actions.contains("tap") || self.actions.contains("longPress")
    }

    fn unlabeled(&self) -> bool {
        self.label.is_empty() && self.value.is_empty() && self.tooltip.is_empty()
    }

    pub fn find(&self, id: i64) -> Option<&SemanticsNode> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|c| c.find(id))
    }

    pub fn count(&self) -> usize {
        1 + self.children.iter().map(SemanticsNode::count).sum::<usize>()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SemanticsTree {
    pub roots: Vec<SemanticsNode>,
}

impl SemanticsTree {
    pub fn find(&self, id: i64) -> Option<&SemanticsNode> {
        self.roots.iter().find_map(|r| r.find(id))
    }

    pub fn count(&self) -> usize {
        self.roots.iter().map(SemanticsNode::count).sum()
    }
}

/// Tree-drawing characters and spaces that prefix every line of a diagnostics dump.
fn is_prefix(c: char) -> bool {
    c.is_whitespace() || matches!(c, '│' | '├' | '└' | '─' | '╎' | '┆' | '║')
}

fn quoted(v: &str) -> String {
    let v = v.trim();
    v.strip_prefix('"').and_then(|s| s.strip_suffix('"')).unwrap_or(v).to_string()
}

fn list(v: &str) -> BTreeSet<String> {
    v.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_string).collect()
}

fn rect(v: &str) -> Option<(f64, f64, f64, f64)> {
    let inner = v.strip_prefix("Rect.fromLTRB(")?.strip_suffix(')')?;
    let n: Vec<f64> = inner.split(',').map(|s| s.trim().parse().ok()).collect::<Option<_>>()?;
    (n.len() == 4).then(|| (n[0], n[1], n[2], n[3]))
}

/// `SemanticsDumpParser`: the text of `debugDumpSemanticsTree*` as a tree. The depth of a node is
/// the column where `SemanticsNode#` starts; property lines belong to the last node. Lines it does
/// not recognise are skipped (CA-06). A dump without nodes (semantics off) gives an empty tree.
pub fn parse_semantics_dump(text: &str) -> SemanticsTree {
    let mut stack: Vec<(usize, SemanticsNode)> = vec![];
    let mut roots = vec![];
    fn close(stack: &mut Vec<(usize, SemanticsNode)>, roots: &mut Vec<SemanticsNode>) {
        let (_, node) = stack.pop().expect("non-empty stack");
        match stack.last_mut() {
            Some((_, parent)) => parent.children.push(node),
            None => roots.push(node),
        }
    }
    for line in text.lines() {
        let col = line.chars().take_while(|&c| is_prefix(c)).count();
        let body = line.trim_start_matches(is_prefix);
        if let Some(rest) = body.strip_prefix("SemanticsNode#") {
            let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
            let Ok(id) = digits.parse() else { continue };
            while stack.last().is_some_and(|(c, _)| *c >= col) {
                close(&mut stack, &mut roots);
            }
            stack.push((col, SemanticsNode { id, ..Default::default() }));
            continue;
        }
        let Some((_, node)) = stack.last_mut() else { continue };
        if let Some(r) = rect(body.trim()) {
            node.rect = r;
            continue;
        }
        let Some((key, value)) = body.split_once(':') else { continue };
        match key.trim() {
            "actions" => node.actions = list(value),
            "flags" => node.flags = list(value),
            "label" => node.label = quoted(value),
            "value" => node.value = quoted(value),
            "hint" => node.hint = quoted(value),
            "tooltip" => node.tooltip = quoted(value),
            _ => {}
        }
    }
    while !stack.is_empty() {
        close(&mut stack, &mut roots);
    }
    SemanticsTree { roots }
}

/// `minTapTarget`: 44 pt on iOS and macOS, 48 dp elsewhere (`getVM().operatingSystem`).
pub fn min_tap_target(operating_system: &str) -> f64 {
    if matches!(operating_system, "ios" | "macos") { 44.0 } else { 48.0 }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum A11yRule {
    TapTarget,
    MissingLabel,
}

impl A11yRule {
    pub fn code(self) -> &'static str {
        match self {
            Self::TapTarget => "tap-target",
            Self::MissingLabel => "missing-label",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
}

#[derive(Clone, Debug, PartialEq)]
pub struct A11yIssue {
    pub rule: A11yRule,
    pub severity: Severity,
    pub node_id: i64,
}

const LABELED_FLAGS: [&str; 4] = ["isButton", "isLink", "isImage", "isTextField"];

/// `A11yRules` over the whole tree, errors first, then in traversal order.
pub fn audit(tree: &SemanticsTree, min_tap_target: f64) -> Vec<A11yIssue> {
    fn walk(n: &SemanticsNode, min: f64, out: &mut Vec<A11yIssue>) {
        let skip = n.flags.contains("isHidden") || n.width() <= 0.0 || n.height() <= 0.0;
        if !skip {
            if n.tappable() && n.width().min(n.height()) < min {
                out.push(A11yIssue { rule: A11yRule::TapTarget, severity: Severity::Warning, node_id: n.id });
            }
            let needs_label = n.tappable() || LABELED_FLAGS.iter().any(|f| n.flags.contains(*f));
            if needs_label && n.unlabeled() {
                out.push(A11yIssue { rule: A11yRule::MissingLabel, severity: Severity::Error, node_id: n.id });
            }
        }
        for c in &n.children {
            walk(c, min, out);
        }
    }
    let mut out = vec![];
    for r in &tree.roots {
        walk(r, min_tap_target, &mut out);
    }
    out.sort_by_key(|i| i.severity); // stable: traversal order within a severity
    out
}

#[derive(Clone, Debug, PartialEq)]
pub enum AccessibilityEvent {
    SemanticsEnabled { session_id: SessionId },
    AuditCompleted { session_id: SessionId, errors: usize, warnings: usize },
    SemanticsReleased { session_id: SessionId },
}

/// One per session. `issues` always match `tree`; a new tree recomputes everything.
#[derive(Default)]
pub struct AccessibilityAudit {
    tree: Option<SemanticsTree>,
    issues: Vec<A11yIssue>,
    semantics_handle: Option<String>,
    captured_at: Option<i64>,
}

impl AccessibilityAudit {
    pub fn tree(&self) -> Option<&SemanticsTree> {
        self.tree.as_ref()
    }

    pub fn issues(&self) -> &[A11yIssue] {
        &self.issues
    }

    pub fn captured_at(&self) -> Option<i64> {
        self.captured_at
    }

    pub fn semantics_enabled(&self) -> bool {
        self.semantics_handle.is_some()
    }

    pub fn enabled(&mut self, session_id: &SessionId, handle: String) -> AccessibilityEvent {
        self.semantics_handle = Some(handle);
        AccessibilityEvent::SemanticsEnabled { session_id: session_id.clone() }
    }

    pub fn completed(
        &mut self,
        session_id: &SessionId,
        tree: SemanticsTree,
        min_tap_target: f64,
        now_ms: i64,
    ) -> AccessibilityEvent {
        self.issues = audit(&tree, min_tap_target);
        self.tree = Some(tree);
        self.captured_at = Some(now_ms);
        let errors = self.issues.iter().filter(|i| i.severity == Severity::Error).count();
        AccessibilityEvent::AuditCompleted {
            session_id: session_id.clone(),
            errors,
            warnings: self.issues.len() - errors,
        }
    }

    /// Hands the handle over once, so `dispose` runs a single time (CA-08).
    pub fn release(&mut self, session_id: &SessionId) -> Option<(String, AccessibilityEvent)> {
        let handle = self.semantics_handle.take()?;
        Some((handle, AccessibilityEvent::SemanticsReleased { session_id: session_id.clone() }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BUTTON: &str = "SemanticsNode#1\n │ Rect.fromLTRB(0.0, 0.0, 40.0, 40.0)\n │ actions: tap\n │ flags: isButton\n │ label: \"OK\"";

    fn node(dump: &str) -> SemanticsNode {
        parse_semantics_dump(dump).roots.remove(0)
    }

    #[test]
    fn spec_0012_ca_01_parses_rect_actions_flags_and_label() {
        let n = node(BUTTON);
        assert_eq!((n.id, n.width(), n.height(), n.label.as_str()), (1, 40.0, 40.0, "OK"));
        assert!(n.actions.contains("tap") && n.flags.contains("isButton"));
    }

    #[test]
    fn spec_0012_ca_02_forty_points_on_android_is_a_tap_target_issue() {
        let issues = audit(&parse_semantics_dump(BUTTON), min_tap_target("android"));
        assert_eq!(issues, [A11yIssue { rule: A11yRule::TapTarget, severity: Severity::Warning, node_id: 1 }]);
    }

    #[test]
    fn spec_0012_ca_03_forty_four_points_on_ios_passes() {
        let dump = BUTTON.replace("40.0, 40.0", "44.0, 44.0");
        assert!(audit(&parse_semantics_dump(&dump), min_tap_target("ios")).is_empty());
    }

    #[test]
    fn spec_0012_ca_04_tappable_node_without_label_value_or_tooltip_is_an_error() {
        let dump = "SemanticsNode#3\n   Rect.fromLTRB(0.0, 0.0, 48.0, 48.0)\n   actions: tap";
        let issues = audit(&parse_semantics_dump(dump), 48.0);
        assert_eq!(issues, [A11yIssue { rule: A11yRule::MissingLabel, severity: Severity::Error, node_id: 3 }]);
    }

    #[test]
    fn spec_0012_ca_05_hidden_nodes_are_not_audited() {
        let dump = "SemanticsNode#4\n   Rect.fromLTRB(0.0, 0.0, 10.0, 10.0)\n   actions: tap\n   flags: isHidden";
        assert!(audit(&parse_semantics_dump(dump), 48.0).is_empty());
    }

    #[test]
    fn spec_0012_ca_06_unknown_lines_are_ignored() {
        let dump = format!("{BUTTON}\n │ sortKey: OrdinalSortKey#1(order: 1.0)\n │ ??? garbage line");
        assert_eq!(node(&dump).label, "OK");
    }

    #[test]
    fn nesting_follows_the_tree_drawing_columns() {
        let dump = "SemanticsNode#0\n │ Rect.fromLTRB(0.0, 0.0, 800.0, 600.0)\n │\n ├─SemanticsNode#1\n │ │ Rect.fromLTRB(0.0, 0.0, 10.0, 10.0)\n │ │\n │ └─SemanticsNode#2\n │     label: \"deep\"\n │\n └─SemanticsNode#3\n     tooltip: \"Info\"\n";
        let t = parse_semantics_dump(dump);
        let root = &t.roots[0];
        assert_eq!(root.children.iter().map(|c| c.id).collect::<Vec<_>>(), [1, 3]);
        assert_eq!(root.children[0].children[0].label, "deep");
        assert_eq!((t.count(), t.find(3).map(|n| n.tooltip.as_str())), (4, Some("Info")));
        assert!(parse_semantics_dump("Semantics not generated.").roots.is_empty());
    }

    #[test]
    fn release_hands_the_handle_over_once() {
        let (mut a, id) = (AccessibilityAudit::default(), SessionId("s".into()));
        a.enabled(&id, "objects/1".into());
        assert_eq!(a.release(&id).map(|(h, _)| h), Some("objects/1".into()));
        assert!(a.release(&id).is_none());
    }

    #[test]
    fn spec_0012_nfr_three_thousand_nodes_parse_and_audit_fast() {
        let mut dump = String::from("SemanticsNode#0\n │ Rect.fromLTRB(0.0, 0.0, 800.0, 600.0)\n");
        for i in 1..3000 {
            dump.push_str(&format!(
                " ├─SemanticsNode#{i}\n │   Rect.fromLTRB(0.0, 0.0, 40.0, 40.0)\n │   actions: tap\n │   flags: isButton\n"
            ));
        }
        let start = std::time::Instant::now();
        let issues = audit(&parse_semantics_dump(&dump), 48.0);
        assert_eq!(issues.len(), 2 * 2999);
        assert!(start.elapsed().as_millis() < 100, "{:?}", start.elapsed());
    }
}
