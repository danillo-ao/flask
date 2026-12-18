/// File + 1-based line and optional 1-based column to open in the editor.
final class SourceLocation {
  const SourceLocation({required this.uri, required this.line, this.column});
  final String uri; // `file:` or `package:`
  final int line;
  final int? column;

  @override
  bool operator ==(Object other) =>
      other is SourceLocation &&
      other.uri == uri &&
      other.line == line &&
      other.column == column;
  @override
  int get hashCode => Object.hash(uri, line, column);
}
