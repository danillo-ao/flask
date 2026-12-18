/// Debug session id; equals the IDE session id (a UUID in VS Code).
final class SessionId {
  const SessionId(this.value);
  final String value;

  @override
  bool operator ==(Object other) => other is SessionId && other.value == value;
  @override
  int get hashCode => value.hashCode;
  @override
  String toString() => value;
}
