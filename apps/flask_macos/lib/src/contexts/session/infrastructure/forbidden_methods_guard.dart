/// VM Service methods Flask never calls (SPEC-0002 sections 7 and 9).
/// Execution control belongs to the IDE.
const forbiddenVmServiceMethods = <String>{
  'pause',
  'resume',
  'addBreakpoint',
  'addBreakpointWithScriptUri',
  'addBreakpointAtEntry',
  'removeBreakpoint',
  'setBreakpointState',
  'setExceptionPauseMode',
  'setIsolatePauseMode',
  'kill',
  'reloadSources',
  'requestHeapSnapshot',
};

/// Thrown when code tries to send a forbidden method: a programming error.
final class ForbiddenVmServiceMethodError extends Error {
  ForbiddenVmServiceMethodError(this.method);
  final String method;
  @override
  String toString() =>
      'ForbiddenVmServiceMethodError: "$method" is never '
      'allowed (SPEC-0002 section 7)';
}

void assertVmServiceMethodAllowed(String method) {
  if (forbiddenVmServiceMethods.contains(method)) {
    throw ForbiddenVmServiceMethodError(method);
  }
}
