/// Which side must be updated after a `protocolVersion` mismatch.
enum BridgeVersionIssue { none, extensionOutdated, flaskOutdated }

final class IdeLinkInfo {
  const IdeLinkInfo({
    required this.linkId,
    required this.ideName,
    required this.workspaceFolders,
  });
  final String linkId;
  final String ideName;
  final List<String> workspaceFolders;
}

final class BridgeStatus {
  const BridgeStatus({
    this.links = const [],
    this.versionIssue = BridgeVersionIssue.none,
  });
  final List<IdeLinkInfo> links; // connected links only
  final BridgeVersionIssue versionIssue; // latest mismatch seen

  bool get connected => links.isNotEmpty;
}

/// What the presentation layer observes.
abstract interface class BridgeStatusQuery {
  BridgeStatus get current;
  Stream<BridgeStatus> get changes;
}
