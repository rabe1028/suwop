// Generated from Rust schema. Run make generate-types; do not edit.
import Foundation

extension ShellOperation {
    public enum Kind: String, CaseIterable, Sendable {
        case `amazonHashFile`
        case `amazonHttp`
        case `amazonUpload`
        case `appleAlbumCreate`
        case `appleAlbumEdit`
        case `appleAlbums`
        case `appleChanges`
        case `appleCollectionEdit`
        case `appleCurrentImage`
        case `appleCurrentMedia`
        case `appleEditClose`
        case `appleEditInspect`
        case `appleEditOpen`
        case `appleEditSave`
        case `appleExport`
        case `appleFavorite`
        case `appleFingerprint`
        case `appleHint`
        case `appleImport`
        case `appleImportReadback`
        case `appleImportStaged`
        case `appleMetadataBatchVerified`
        case `appleMetadataObserve`
        case `appleRawInspect`
        case `appleReversionInspect`
        case `appleRevert`
        case `appleScanClose`
        case `appleScanNext`
        case `appleScanOpen`
        case `appleTrash`
        case `appleTrashApply`
        case `appleTrashInspect`
        case `appleVisibilityApply`
        case `appleVisibilityInspect`
        case `authenticateProtected`
        case `beginOrdinaryLivePairRead`
        case `capturePrivateMediaBatch`
        case `capturePrivateMediaKey`
        case `cleanup`
        case `confirmAppleTrash`
        case `confirmAppleVisibility`
        case `confirmForgetUpload`
        case `confirmForgetUploadIntent`
        case `confirmImmichArchive`
        case `confirmImmichLiveKeep`
        case `confirmImmichLivePlacement`
        case `confirmImmichVisibility`
        case `confirmPasteEdits`
        case `confirmReversion`
        case `confirmTrash`
        case `confirmUploadResume`
        case `copyFile`
        case `drainCapturedPrivateMedia`
        case `drainCapturedPrivateMediaBatch`
        case `editImage`
        case `endOrdinaryLivePairRead`
        case `hashFile`
        case `http`
        case `httpDeletion`
        case `importHttp`
        case `inspectCurrentImage`
        case `inspectCurrentMediaFile`
        case `inspectImageEncoding`
        case `inspectImmichLockedMediaStorage`
        case `ordinaryLivePairReadHttp`
        case `playMedia`
        case `playOrdinaryLivePairRead`
        case `prepareCurrentLive`
        case `prepareCurrentMovie`
        case `prepareImmichLockedLive`
        case `prepareImmichLockedVideo`
        case `publishImmichLockedLive`
        case `publishOrdinaryLivePairImage`
        case `publishStagedImage`
        case `quiesceImmichLockedMedia`
        case `randomId`
        case `readCredential`
        case `readImmichLockedLiveMember`
        case `readImmichLockedVideo`
        case `readOrdinaryLivePairImage`
        case `readStagedImage`
        case `releaseAllStagedImages`
        case `releaseImmichLockedLive`
        case `releaseImmichLockedMediaGeneration`
        case `releaseImmichLockedVideo`
        case `releaseImportStaging`
        case `releaseOrdinaryLivePairImage`
        case `releaseStagedImage`
        case `removeAmazonCredential`
        case `removeCredential`
        case `renderCurrentImage`
        case `renewImmichLockedMediaAcquisition`
        case `resolveImportResource`
        case `retireImmichLockedVideoPending`
        case `saveCredential`
        case `scheduleImmichLockedCheck`
        case `scheduleImmichLockedExpiry`
        case `scheduleImmichLockedMediaAcquisitionExpiry`
        case `shareFiles`
        case `sharingWorkspace`
        case `showRawDiagnosis`
        case `stageImportFiles`
        case `wait`
        case `workspace`
    }

    public var kind: Kind? { Kind(rawValue: type) }

    static let completionEffects: Set<String> = [
        "appleEditClose",
        "appleScanClose",
        "appleTrashApply",
        "appleVisibilityApply",
        "cleanup",
        "drainCapturedPrivateMedia",
        "drainCapturedPrivateMediaBatch",
        "endOrdinaryLivePairRead",
        "releaseAllStagedImages",
        "releaseImmichLockedLive",
        "releaseImmichLockedMediaGeneration",
        "releaseImmichLockedVideo",
        "releaseImportStaging",
        "releaseOrdinaryLivePairImage",
        "releaseStagedImage",
        "removeAmazonCredential",
        "removeCredential",
        "retireImmichLockedVideoPending",
    ]
}

public enum SessionDrain {
    private enum Policy {
        case independent
        case independentWithMedia
    }

    private static let overrides: [String: Policy] = [
        "checkImmichLockedSession": .independentWithMedia,
        "inspectImmichLiveResources": .independent,
        "playOrdinaryLivePair": .independent,
        "requestImmichLockedLive": .independent,
        "requestImmichLockedVideo": .independent,
        "retryPrivateMediaCleanup": .independent,
    ]

    public static func isIndependent(_ eventType: String?, media: Bool) -> Bool {
        switch eventType.flatMap({ overrides[$0] }) {
        case .independent: true
        case .independentWithMedia: media
        case nil: false
        }
    }
}

private struct GeneratedSchemaKey: CodingKey {
    let stringValue: String
    var intValue: Int? { nil }
    init?(stringValue: String) { self.stringValue = stringValue }
    init?(intValue: Int) { return nil }
}
private func requireSchemaKeys(_ decoder: any Decoder, allowed: Set<String>) throws {
    let values = try decoder.container(keyedBy: GeneratedSchemaKey.self)
    guard Set(values.allKeys.map(\.stringValue)).isSubset(of: allowed) else {
        throw DecodingError.dataCorrupted(.init(
            codingPath: decoder.codingPath, debugDescription: "Unknown object field"
        ))
    }
}

public struct Accepted204: Codable, Sendable {
    public var attemptId: String
    public var batchId: String
    public var intentDigest: String
    public var key: AssetKey
    public var stepId: String
    public init(attemptId: String, batchId: String, intentDigest: String, key: AssetKey, stepId: String) {
        self.attemptId = attemptId
        self.batchId = batchId
        self.intentDigest = intentDigest
        self.key = key
        self.stepId = stepId
    }
    private enum CodingKeys: String, CodingKey { case attemptId, batchId, intentDigest, key, stepId }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["attemptId", "batchId", "intentDigest", "key", "stepId"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        attemptId = try values.decode(String.self, forKey: .attemptId)
        batchId = try values.decode(String.self, forKey: .batchId)
        intentDigest = try values.decode(String.self, forKey: .intentDigest)
        key = try values.decode(AssetKey.self, forKey: .key)
        stepId = try values.decode(String.self, forKey: .stepId)
    }
}

public enum AdjustmentBase: String, Codable, CaseIterable, Sendable {
    case `original`
    case `rendered`
}

public enum AlbumAction: String, Codable, CaseIterable, Sendable {
    case `rename`
    case `add`
    case `remove`
    case `delete`
}

public struct AlbumCursor: Codable, Sendable {
    public var id: Int64?
    public var name: String?
    public var ordinal: Int64
    public var scope: Int64
    public init(id: Int64? = nil, name: String? = nil, ordinal: Int64, scope: Int64) {
        self.id = id
        self.name = name
        self.ordinal = ordinal
        self.scope = scope
    }
}

public enum AlbumDateOrder: String, Codable, CaseIterable, Sendable {
    case `asc`
    case `desc`
}

public struct AlbumEdit: Codable, Sendable {
    public var action: AlbumAction
    public var keys: [AssetKey]
    public var title: String?
    public init(action: AlbumAction, keys: [AssetKey] = [], title: String? = nil) {
        self.action = action
        self.keys = keys
        self.title = title
    }
}

public struct AlbumKey: Codable, Sendable {
    public var provider: Provider
    public var scope: String
    public var albumID: String
    public init(provider: Provider, scope: String, albumID: String) {
        self.provider = provider
        self.scope = scope
        self.albumID = albumID
    }
}

public enum AlbumListOrder: String, Codable, CaseIterable, Sendable {
    case `original`
    case `name`
}

public struct AlbumMemberKey: Codable, Sendable {
    public var key: AssetKey
    public var ordinal: Int64
    public init(key: AssetKey, ordinal: Int64) {
        self.key = key
        self.ordinal = ordinal
    }
}

public struct AlbumMembers: Codable, Sendable {
    public var after: Int64?
    public var key: AlbumKey
    public var limit: Int64
    public var photoId: Int64?
    public init(after: Int64? = nil, key: AlbumKey, limit: Int64, photoId: Int64? = nil) {
        self.after = after
        self.key = key
        self.limit = limit
        self.photoId = photoId
    }
}

public enum AlbumMembershipExpectation: String, Codable, CaseIterable, Sendable {
    case `absent`
    case `present`
}

public enum AlbumMembershipObservation: String, Codable, CaseIterable, Sendable {
    case `notChecked`
    case `noAccessibleMemberships`
    case `accessibleMembershipsRemain`
}

public struct AlbumPermissions: Codable, Sendable {
    public var add: Bool
    public var delete: Bool
    public var remove: Bool
    public var rename: Bool
    public init(add: Bool, delete: Bool, remove: Bool, rename: Bool) {
        self.add = add
        self.delete = delete
        self.remove = remove
        self.rename = rename
    }
}

public enum AlbumPhotoOrder: String, Codable, CaseIterable, Sendable {
    case `original`
    case `newest`
    case `oldest`
}

public struct AlbumSnapshot: Codable, Sendable {
    public var access: ScanAccess
    public var albums: [StoredAlbum]
    public var collections: [StoredCollection]
    public var provider: Provider
    public var scope: String
    public init(access: ScanAccess, albums: [StoredAlbum] = [], collections: [StoredCollection] = [], provider: Provider, scope: String) {
        self.access = access
        self.albums = albums
        self.collections = collections
        self.provider = provider
        self.scope = scope
    }
}

public struct AlbumSummary: Codable, Sendable {
    public var cover: PreviewRef?
    public var cursor: AlbumCursor
    public var fullAccess: Bool
    public var key: AlbumKey
    public var kind: CollectionKind?
    public var permissions: AlbumPermissions
    public var title: String
    public var visibleCount: Int64
    public init(cover: PreviewRef? = nil, cursor: AlbumCursor, fullAccess: Bool, key: AlbumKey, kind: CollectionKind? = nil, permissions: AlbumPermissions, title: String, visibleCount: Int64) {
        self.cover = cover
        self.cursor = cursor
        self.fullAccess = fullAccess
        self.key = key
        self.kind = kind
        self.permissions = permissions
        self.title = title
        self.visibleCount = visibleCount
    }
}

public struct Albums: Codable, Sendable {
    public var after: AlbumCursor?
    public var key: AlbumKey?
    public var limit: Int64
    public var sort: AlbumListOrder?
    public init(after: AlbumCursor? = nil, key: AlbumKey? = nil, limit: Int64, sort: AlbumListOrder? = nil) {
        self.after = after
        self.key = key
        self.limit = limit
        self.sort = sort
    }
}

public struct Alias: Codable, Sendable {
    public var destination: Placement
    public var edgeId: String
    public var id: String
    public var resourceId: String
    public var role: Role
    public init(destination: Placement, edgeId: String, id: String, resourceId: String, role: Role) {
        self.destination = destination
        self.edgeId = edgeId
        self.id = id
        self.resourceId = resourceId
        self.role = role
    }
    private enum CodingKeys: String, CodingKey { case destination, edgeId, id, resourceId, role }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["destination", "edgeId", "id", "resourceId", "role"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        destination = try values.decode(Placement.self, forKey: .destination)
        edgeId = try values.decode(String.self, forKey: .edgeId)
        id = try values.decode(String.self, forKey: .id)
        resourceId = try values.decode(String.self, forKey: .resourceId)
        role = try values.decode(Role.self, forKey: .role)
    }
}

public struct AmazonConnection: Codable, Sendable {
    public var credentialID: String
    public var ownerId: String
    public var rootId: String
    public var scope: String
    public init(credentialID: String, ownerId: String, rootId: String, scope: String) {
        self.credentialID = credentialID
        self.ownerId = ownerId
        self.rootId = rootId
        self.scope = scope
    }
}

public struct AmazonHash: Codable, Sendable {
    public var md5: String
    public var sha1: String
    public var signature: FileSignature
    public init(md5: String, sha1: String, signature: FileSignature) {
        self.md5 = md5
        self.sha1 = sha1
        self.signature = signature
    }
}

public struct AmazonRequest: Codable, Sendable {
    public var credentialID: String
    public var http: HttpRequest
    public init(credentialID: String, http: HttpRequest) {
        self.credentialID = credentialID
        self.http = http
    }
}

public struct AmazonResponse: Codable, Sendable {
    public var body: JSONValue
    public var location: String?
    public var path: String?
    public var status: Int64
    public init(body: JSONValue, location: String? = nil, path: String? = nil, status: Int64) {
        self.body = body
        self.location = location
        self.path = path
        self.status = status
    }
}

public struct AmazonUploadRecord: Codable, Sendable {
    public var md5: String
    public var name: String
    public var nodeId: String?
    public var receiptId: String
    public var scope: String
    public var signature: FileSignature
    public var verified: Bool
    public init(md5: String, name: String, nodeId: String? = nil, receiptId: String, scope: String, signature: FileSignature, verified: Bool) {
        self.md5 = md5
        self.name = name
        self.nodeId = nodeId
        self.receiptId = receiptId
        self.scope = scope
        self.signature = signature
        self.verified = verified
    }
}

public struct AmazonUploadSubmission: Codable, Sendable {
    public var failure: String?
    public var response: AmazonResponse?
    public var submitted: Bool
    public init(failure: String? = nil, response: AmazonResponse? = nil, submitted: Bool) {
        self.failure = failure
        self.response = response
        self.submitted = submitted
    }
}

public struct AnalysisBudget: Codable, Sendable {
    public var cacheBytes: Int64
    public var maxBatchRows: Int64
    public var workingBytes: Int64
    public init(cacheBytes: Int64, maxBatchRows: Int64, workingBytes: Int64) {
        self.cacheBytes = cacheBytes
        self.maxBatchRows = maxBatchRows
        self.workingBytes = workingBytes
    }
}

public struct AnalysisModel: Codable, Sendable {
    public var dimensions: Int64
    public var name: String
    public var preprocessing: String
    public var rendition: String
    public var version: String
    public init(dimensions: Int64, name: String, preprocessing: String, rendition: String, version: String) {
        self.dimensions = dimensions
        self.name = name
        self.preprocessing = preprocessing
        self.rendition = rendition
        self.version = version
    }
}

public struct AnalysisStatus: Codable, Sendable {
    public var activeGeneration: Int64?
    public var awaitingEmbeddings: Int64
    public var budget: AnalysisBudget
    public var error: String?
    public var generation: Int64
    public var indexed: Int64
    public var model: AnalysisModel
    public var modelKey: String
    public var queuedVectors: Int64
    public var skipped: Int64
    public var state: String
    public init(activeGeneration: Int64? = nil, awaitingEmbeddings: Int64, budget: AnalysisBudget, error: String? = nil, generation: Int64, indexed: Int64, model: AnalysisModel, modelKey: String, queuedVectors: Int64, skipped: Int64, state: String) {
        self.activeGeneration = activeGeneration
        self.awaitingEmbeddings = awaitingEmbeddings
        self.budget = budget
        self.error = error
        self.generation = generation
        self.indexed = indexed
        self.model = model
        self.modelKey = modelKey
        self.queuedVectors = queuedVectors
        self.skipped = skipped
        self.state = state
    }
}

public struct AnchorReply: Codable, Sendable {
    public var cursor: Cursor?
    public var position: PhotoPosition?
    public var seq: Int64
    public init(cursor: Cursor? = nil, position: PhotoPosition? = nil, seq: Int64) {
        self.cursor = cursor
        self.position = position
        self.seq = seq
    }
}

public struct AppleAdjustment: Codable, Sendable {
    public var data: String
    public var formatIdentifier: String
    public var formatVersion: String
    public init(data: String, formatIdentifier: String, formatVersion: String) {
        self.data = data
        self.formatIdentifier = formatIdentifier
        self.formatVersion = formatVersion
    }
    private enum CodingKeys: String, CodingKey { case data, formatIdentifier, formatVersion }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["data", "formatIdentifier", "formatVersion"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        data = try values.decode(String.self, forKey: .data)
        formatIdentifier = try values.decode(String.self, forKey: .formatIdentifier)
        formatVersion = try values.decode(String.self, forKey: .formatVersion)
    }
}

public struct AppleAlbumMemberObservation: Codable, Sendable {
    public var isMember: Bool
    public var key: AssetKey
    public init(isMember: Bool, key: AssetKey) {
        self.isMember = isMember
        self.key = key
    }
}

public struct AppleDescription: Codable, Sendable {
    public var asset: StoredAsset
    public var metadata: AssetMetadata?
    public init(asset: StoredAsset, metadata: AssetMetadata? = nil) {
        self.asset = asset
        self.metadata = metadata
    }
}

public struct AppleEditInput: Codable, Sendable {
    public var adjustment: AppleAdjustment?
    public var asset: StoredAsset
    public var canEdit: Bool
    public var defaultFormat: String?
    public var hasAdjustments: Bool
    public var image: ImageEncodingFacts
    public var path: String
    public var supportedFormats: [String]
    public var token: String
    public init(adjustment: AppleAdjustment? = nil, asset: StoredAsset, canEdit: Bool, defaultFormat: String? = nil, hasAdjustments: Bool, image: ImageEncodingFacts, path: String, supportedFormats: [String] = [], token: String) {
        self.adjustment = adjustment
        self.asset = asset
        self.canEdit = canEdit
        self.defaultFormat = defaultFormat
        self.hasAdjustments = hasAdjustments
        self.image = image
        self.path = path
        self.supportedFormats = supportedFormats
        self.token = token
    }
}

public struct AppleEditResult: Codable, Sendable {
    public var adjustment: AppleAdjustment
    public var asset: StoredAsset
    public var image: ImageEncodingFacts
    public init(adjustment: AppleAdjustment, asset: StoredAsset, image: ImageEncodingFacts) {
        self.adjustment = adjustment
        self.asset = asset
        self.image = image
    }
}

public struct AppleFacts: Codable, Sendable {
    public var asset: StoredAsset
    public var burst: Bool
    public var canDelete: Bool
    public var fullAccess: Bool
    public var live: Bool
    public var metadata: AssetMetadata?
    public var shared: Bool
    public init(asset: StoredAsset, burst: Bool, canDelete: Bool, fullAccess: Bool, live: Bool, metadata: AssetMetadata? = nil, shared: Bool) {
        self.asset = asset
        self.burst = burst
        self.canDelete = canDelete
        self.fullAccess = fullAccess
        self.live = live
        self.metadata = metadata
        self.shared = shared
    }
}

public struct AppleFavoriteWitness: Codable, Sendable {
    public var isFavorite: Bool
    public var key: AssetKey
    public var revision: String
    public init(isFavorite: Bool = false, key: AssetKey, revision: String) {
        self.isFavorite = isFavorite
        self.key = key
        self.revision = revision
    }
}

public struct AppleImportEntry: Codable, Sendable {
    public var file: TransferFile
    public var kind: String
    public init(file: TransferFile, kind: String) {
        self.file = file
        self.kind = kind
    }
}

public struct AppleImportPlan: Codable, Sendable {
    public var entries: [AppleImportEntry]
    public var metadata: StoredAsset
    public init(entries: [AppleImportEntry] = [], metadata: StoredAsset) {
        self.entries = entries
        self.metadata = metadata
    }
}

public struct AppleMetadataMember: Codable, Sendable {
    public var before: StoredAsset
    public var change: MetadataChange
    public init(before: StoredAsset, change: MetadataChange) {
        self.before = before
        self.change = change
    }
}

public struct AppleReversionFacts: Codable, Sendable {
    public var asset: StoredAsset
    public var canEdit: Bool
    public var hasAdjustments: Bool
    public init(asset: StoredAsset, canEdit: Bool, hasAdjustments: Bool) {
        self.asset = asset
        self.canEdit = canEdit
        self.hasAdjustments = hasAdjustments
    }
}

public struct AppleReversionResult: Codable, Sendable {
    public var facts: AppleReversionFacts
    public var originals: TransferBundle
    public init(facts: AppleReversionFacts, originals: TransferBundle) {
        self.facts = facts
        self.originals = originals
    }
}

public struct AppleTrashInspection: Codable, Sendable {
    public var assets: [AppleFacts]
    public var fullAccess: Bool
    public var scope: String
    public init(assets: [AppleFacts] = [], fullAccess: Bool, scope: String) {
        self.assets = assets
        self.fullAccess = fullAccess
        self.scope = scope
    }
}

public struct AppleTrashOperation: Codable, Sendable {
    public var assets: [StoredAsset]
    public var id: String
    public var outcome: AppleTrashOutcome
    public var scope: String
    public var visibility: AppleTrashVisibility?
    public init(assets: [StoredAsset] = [], id: String, outcome: AppleTrashOutcome, scope: String, visibility: AppleTrashVisibility? = nil) {
        self.assets = assets
        self.id = id
        self.outcome = outcome
        self.scope = scope
        self.visibility = visibility
    }
}

public enum AppleTrashOutcome: String, Codable, CaseIterable, Sendable {
    case `unknown`
    case `applied`
    case `notApplied`
}

public struct AppleTrashPrompt: Codable, Sendable {
    public var both: Bool
    public var keys: [AssetKey]
    public var names: [String]
    public var scope: String
    public init(both: Bool, keys: [AssetKey] = [], names: [String] = [], scope: String) {
        self.both = both
        self.keys = keys
        self.names = names
        self.scope = scope
    }
}

public struct AppleTrashResult: Codable, Sendable {
    public var applied: Bool
    public var error: String?
    public init(applied: Bool, error: String? = nil) {
        self.applied = applied
        self.error = error
    }
}

public struct AppleTrashSummary: Codable, Sendable {
    public var count: Int64
    public var id: String
    public var names: [String]
    public var outcome: AppleTrashOutcome
    public var visibility: AppleTrashVisibility?
    public init(count: Int64, id: String, names: [String] = [], outcome: AppleTrashOutcome, visibility: AppleTrashVisibility? = nil) {
        self.count = count
        self.id = id
        self.names = names
        self.outcome = outcome
        self.visibility = visibility
    }
}

public enum AppleTrashVisibility: String, Codable, CaseIterable, Sendable {
    case `present`
    case `absent`
    case `mixed`
}

public enum AppleVisibility: String, Codable, CaseIterable, Sendable {
    case `unknown`
    case `visible`
    case `hidden`
}

public struct AppleVisibilityApply: Codable, Sendable {
    public var action: VisibilityAction
    public var id: String
    public var scope: String
    public var targets: [VisibilityApplyTarget]
    public init(action: VisibilityAction, id: String, scope: String, targets: [VisibilityApplyTarget] = []) {
        self.action = action
        self.id = id
        self.scope = scope
        self.targets = targets
    }
}

public struct AppleVisibilityFacts: Codable, Sendable {
    public var canEditProperties: Bool
    public var freshRevision: String
    public var fullAccess: Bool
    public var identity: VisibilityIdentity
    public var key: AssetKey
    public var visibility: AppleVisibility
    public init(canEditProperties: Bool, freshRevision: String, fullAccess: Bool, identity: VisibilityIdentity, key: AssetKey, visibility: AppleVisibility) {
        self.canEditProperties = canEditProperties
        self.freshRevision = freshRevision
        self.fullAccess = fullAccess
        self.identity = identity
        self.key = key
        self.visibility = visibility
    }
}

public struct AppleVisibilityInspection: Codable, Sendable {
    public var assets: [AppleVisibilityFacts]
    public var fullAccess: Bool
    public var scope: String
    public init(assets: [AppleVisibilityFacts] = [], fullAccess: Bool, scope: String) {
        self.assets = assets
        self.fullAccess = fullAccess
        self.scope = scope
    }
}

public struct AppleVisibilityOperation: Codable, Sendable {
    public var action: VisibilityAction
    public var id: String
    public var outcome: VisibilityOutcome
    public var scope: String
    public var targets: [VisibilityTarget]
    public init(action: VisibilityAction, id: String, outcome: VisibilityOutcome, scope: String, targets: [VisibilityTarget] = []) {
        self.action = action
        self.id = id
        self.outcome = outcome
        self.scope = scope
        self.targets = targets
    }
}

public struct AppleVisibilityPrompt: Codable, Sendable {
    public var action: VisibilityAction
    public var count: Int64
    public var id: String
    public init(action: VisibilityAction, count: Int64, id: String) {
        self.action = action
        self.count = count
        self.id = id
    }
}

public struct AppleVisibilityResult: Codable, Sendable {
    public var outcome: VisibilityOutcome
    public init(outcome: VisibilityOutcome) {
        self.outcome = outcome
    }
}

public struct AppleVisibilitySummary: Codable, Sendable {
    public var action: VisibilityAction
    public var canInspect: Bool
    public var canUnhide: Bool
    public var count: Int64
    public var id: String
    public var observations: [VisibilityObservation?]
    public var outcome: VisibilityOutcome
    public var photosHandoff: Bool
    public init(action: VisibilityAction, canInspect: Bool, canUnhide: Bool, count: Int64, id: String, observations: [VisibilityObservation?] = [], outcome: VisibilityOutcome, photosHandoff: Bool) {
        self.action = action
        self.canInspect = canInspect
        self.canUnhide = canUnhide
        self.count = count
        self.id = id
        self.observations = observations
        self.outcome = outcome
        self.photosHandoff = photosHandoff
    }
}

public struct AssetKey: Codable, Sendable {
    public var provider: Provider
    public var scope: String
    public var assetID: String
    public init(provider: Provider, scope: String, assetID: String) {
        self.provider = provider
        self.scope = scope
        self.assetID = assetID
    }
}

public struct AssetMetadata: Codable, Sendable {
    public var addedAt: Date?
    public var aperture: Double?
    public var burstID: String?
    public var cameraMake: String?
    public var cameraModel: String?
    public var caption: String?
    public var captionTruncated: Bool?
    public var city: String?
    public var country: String?
    public var duration: Double?
    public var exposureTime: Double?
    public var focalLength: Double?
    public var height: Int64?
    public var isEdited: Bool?
    public var iso: Int64?
    public var keywords: [String]?
    public var kinds: [MediaKind]
    public var lens: String?
    public var people: [AssetPerson]?
    public var rating: Int64?
    public var representsBurst: Bool?
    public var state: String?
    public var width: Int64?
    public init(addedAt: Date? = nil, aperture: Double? = nil, burstID: String? = nil, cameraMake: String? = nil, cameraModel: String? = nil, caption: String? = nil, captionTruncated: Bool? = nil, city: String? = nil, country: String? = nil, duration: Double? = nil, exposureTime: Double? = nil, focalLength: Double? = nil, height: Int64? = nil, isEdited: Bool? = nil, iso: Int64? = nil, keywords: [String]? = nil, kinds: [MediaKind] = [], lens: String? = nil, people: [AssetPerson]? = nil, rating: Int64? = nil, representsBurst: Bool? = nil, state: String? = nil, width: Int64? = nil) {
        self.addedAt = addedAt
        self.aperture = aperture
        self.burstID = burstID
        self.cameraMake = cameraMake
        self.cameraModel = cameraModel
        self.caption = caption
        self.captionTruncated = captionTruncated
        self.city = city
        self.country = country
        self.duration = duration
        self.exposureTime = exposureTime
        self.focalLength = focalLength
        self.height = height
        self.isEdited = isEdited
        self.iso = iso
        self.keywords = keywords
        self.kinds = kinds
        self.lens = lens
        self.people = people
        self.rating = rating
        self.representsBurst = representsBurst
        self.state = state
        self.width = width
    }
}

public struct AssetMetadataEntry: Codable, Sendable {
    public var key: AssetKey
    public var metadata: AssetMetadata
    public init(key: AssetKey, metadata: AssetMetadata) {
        self.key = key
        self.metadata = metadata
    }
}

public struct AssetPerson: Codable, Sendable {
    public var id: String
    public var name: String
    public init(id: String, name: String) {
        self.id = id
        self.name = name
    }
}

public struct AssetRecord: Codable, Sendable {
    public var key: AssetKey
    public init(key: AssetKey) {
        self.key = key
    }
}

public struct AssetReply: Codable, Sendable {
    public var appleHint: Bool?
    public var archiveAction: ImmichArchiveActionHint?
    public var asset: StoredAsset?
    public var liveCandidate: Bool
    public var pastIndex: Bool?
    public var sharedIndex: Bool?
    public var visibilityAction: ImmichVisibilityActionHint?
    public init(appleHint: Bool? = nil, archiveAction: ImmichArchiveActionHint? = nil, asset: StoredAsset? = nil, liveCandidate: Bool, pastIndex: Bool? = nil, sharedIndex: Bool? = nil, visibilityAction: ImmichVisibilityActionHint? = nil) {
        self.appleHint = appleHint
        self.archiveAction = archiveAction
        self.asset = asset
        self.liveCandidate = liveCandidate
        self.pastIndex = pastIndex
        self.sharedIndex = sharedIndex
        self.visibilityAction = visibilityAction
    }
}

public struct AssetTile: Codable, Sendable {
    public var asset: Int64
    public var key: AssetKey
    public var tile: PhotoTile
    public init(asset: Int64, key: AssetKey, tile: PhotoTile) {
        self.asset = asset
        self.key = key
        self.tile = tile
    }
}

public struct AssetTiles: Codable, Sendable {
    public var keys: [AssetKey]
    public init(keys: [AssetKey] = []) {
        self.keys = keys
    }
}

public struct Batch: Codable, Sendable {
    public var formatVersion: Int64
    public var id: String
    public var intent: Intent
    public var latestObservations: [MemberObservation]
    public var steps: [Step]
    public init(formatVersion: Int64, id: String, intent: Intent, latestObservations: [MemberObservation] = [], steps: [Step] = []) {
        self.formatVersion = formatVersion
        self.id = id
        self.intent = intent
        self.latestObservations = latestObservations
        self.steps = steps
    }
    private enum CodingKeys: String, CodingKey { case formatVersion, id, intent, latestObservations, steps }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["formatVersion", "id", "intent", "latestObservations", "steps"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        formatVersion = try values.decode(Int64.self, forKey: .formatVersion)
        id = try values.decode(String.self, forKey: .id)
        intent = try values.decode(Intent.self, forKey: .intent)
        latestObservations = try values.decode([MemberObservation].self, forKey: .latestObservations)
        steps = try values.decode([Step].self, forKey: .steps)
    }
}

public struct BrowserOptions: Codable, Sendable {
    public var albumOrder: AlbumPhotoOrder?
    public var conditions: PhotoConditions?
    public var destination: GalleryDestinationKey?
    public var filter: PhotoFilter
    public var originalMatch: OriginalMatchFilter?
    public var presence: Presence?
    public var provider: Provider?
    public var query: String
    public var referenceDay: Int64?
    public var sort: PhotoSort
    public var source: WindowSource?
    public var timeZone: String?
    public init(albumOrder: AlbumPhotoOrder? = nil, conditions: PhotoConditions? = nil, destination: GalleryDestinationKey? = nil, filter: PhotoFilter, originalMatch: OriginalMatchFilter? = nil, presence: Presence? = nil, provider: Provider? = nil, query: String, referenceDay: Int64? = nil, sort: PhotoSort, source: WindowSource? = nil, timeZone: String? = nil) {
        self.albumOrder = albumOrder
        self.conditions = conditions
        self.destination = destination
        self.filter = filter
        self.originalMatch = originalMatch
        self.presence = presence
        self.provider = provider
        self.query = query
        self.referenceDay = referenceDay
        self.sort = sort
        self.source = source
        self.timeZone = timeZone
    }
}

public struct BurstLookup: Codable, Sendable {
    public var id: Int64
    public init(id: Int64) {
        self.id = id
    }
}

public struct BurstReply: Codable, Sendable {
    public var photos: [Int64]
    public var representative: Int64?
    public var seq: Int64
    public init(photos: [Int64] = [], representative: Int64? = nil, seq: Int64) {
        self.photos = photos
        self.representative = representative
        self.seq = seq
    }
}

public enum CollectionAbility: String, Codable, CaseIterable, Sendable {
    case `createChild`
    case `removeChild`
    case `rename`
    case `delete`
    case `move`
    case `reorderChildren`
    case `reorderPhotos`
    case `dateOrder`
}

public enum CollectionAction: String, Codable, CaseIterable, Sendable {
    case `createFolder`
    case `renameFolder`
    case `deleteFolder`
    case `move`
    case `reorderChildren`
    case `reorderPhotos`
    case `setDateOrder`
}

public struct CollectionEdit: Codable, Sendable {
    public var action: CollectionAction
    public var collections: [AlbumKey]
    public var index: Int64
    public var key: AlbumKey?
    public var order: AlbumDateOrder?
    public var parent: AlbumKey?
    public var photos: [AssetKey]
    public var title: String?
    public init(action: CollectionAction, collections: [AlbumKey] = [], index: Int64, key: AlbumKey? = nil, order: AlbumDateOrder? = nil, parent: AlbumKey? = nil, photos: [AssetKey] = [], title: String? = nil) {
        self.action = action
        self.collections = collections
        self.index = index
        self.key = key
        self.order = order
        self.parent = parent
        self.photos = photos
        self.title = title
    }
}

public enum CollectionKind: String, Codable, CaseIterable, Sendable {
    case `album`
    case `folder`
    case `shared`
    case `smart`
}

public struct CollectionLookup: Codable, Sendable {
    public var keys: [AlbumKey]
    public init(keys: [AlbumKey] = []) {
        self.keys = keys
    }
}

public struct CollectionPage: Codable, Sendable {
    public var after: Int64?
    public var limit: Int64
    public var parent: String?
    public var scope: GalleryDestinationKey
    public init(after: Int64? = nil, limit: Int64, parent: String? = nil, scope: GalleryDestinationKey) {
        self.after = after
        self.limit = limit
        self.parent = parent
        self.scope = scope
    }
}

public struct CollectionRow: Codable, Sendable {
    public var collection: StoredCollection
    public var ordinal: Int64
    public init(collection: StoredCollection, ordinal: Int64) {
        self.collection = collection
        self.ordinal = ordinal
    }
}

public struct ColorAdjustments: Codable, Sendable {
    public var brightness: Int64
    public var contrast: Int64
    public var exposure: Int64
    public var filter: ImageColorFilter
    public var saturation: Int64
    public init(brightness: Int64, contrast: Int64, exposure: Int64, filter: ImageColorFilter, saturation: Int64) {
        self.brightness = brightness
        self.contrast = contrast
        self.exposure = exposure
        self.filter = filter
        self.saturation = saturation
    }
    private enum CodingKeys: String, CodingKey { case brightness, contrast, exposure, filter, saturation }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["brightness", "contrast", "exposure", "filter", "saturation"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        brightness = try values.decode(Int64.self, forKey: .brightness)
        contrast = try values.decode(Int64.self, forKey: .contrast)
        exposure = try values.decode(Int64.self, forKey: .exposure)
        filter = try values.decode(ImageColorFilter.self, forKey: .filter)
        saturation = try values.decode(Int64.self, forKey: .saturation)
    }
}

public enum ColorControlKind: String, Codable, CaseIterable, Sendable {
    case `exposure`
    case `brightness`
    case `contrast`
    case `saturation`
}

public struct ColorControlSpec: Codable, Sendable {
    public var kind: ColorControlKind
    public var maximum: Int64
    public var minimum: Int64
    public init(kind: ColorControlKind, maximum: Int64, minimum: Int64) {
        self.kind = kind
        self.maximum = maximum
        self.minimum = minimum
    }
}

public struct ConnectionName: Codable, Sendable {
    public var key: GalleryDestinationKey
    public var name: String
    public init(key: GalleryDestinationKey, name: String) {
        self.key = key
        self.name = name
    }
}

public struct ConnectionSettings: Codable, Sendable {
    public var address: String
    public var allowHTTP: Bool
    public var credentialID: String
    public init(address: String, allowHTTP: Bool, credentialID: String) {
        self.address = address
        self.allowHTTP = allowHTTP
        self.credentialID = credentialID
    }
}

public struct Coordinates: Codable, Sendable {
    public var latitude: Double
    public var longitude: Double
    public init(latitude: Double, longitude: Double) {
        self.latitude = latitude
        self.longitude = longitude
    }
}

public enum CopyMode: String, Codable, CaseIterable, Sendable {
    case `off`
    case `newOnly`
    case `includeExisting`
    case `rawGaps`
    case `rawThenNew`
}

public struct CopyStatus: Codable, Sendable {
    public var advance: Bool
    public var available: Bool
    public var copied: Int64
    public var destination: GalleryDestinationKey
    public var mode: CopyMode
    public var next: AssetKey?
    public var paused: Bool
    public var skipped: Int64
    public init(advance: Bool, available: Bool, copied: Int64, destination: GalleryDestinationKey, mode: CopyMode, next: AssetKey? = nil, paused: Bool, skipped: Int64) {
        self.advance = advance
        self.available = available
        self.copied = copied
        self.destination = destination
        self.mode = mode
        self.next = next
        self.paused = paused
        self.skipped = skipped
    }
}

public struct CurrentImageExport: Codable, Sendable {
    public var asset: StoredAsset
    public var freshAsset: StoredAsset
    public var image: CurrentImageFacts
    public var path: String
    public init(asset: StoredAsset, freshAsset: StoredAsset, image: CurrentImageFacts, path: String) {
        self.asset = asset
        self.freshAsset = freshAsset
        self.image = image
        self.path = path
    }
}

public struct CurrentImageFacts: Codable, Sendable {
    public var contentType: String
    public var frames: Int64
    public var height: Int64
    public var orientation: Int64
    public var width: Int64
    public init(contentType: String, frames: Int64, height: Int64, orientation: Int64, width: Int64) {
        self.contentType = contentType
        self.frames = frames
        self.height = height
        self.orientation = orientation
        self.width = width
    }
}

public struct CurrentImageMetadata: Codable, Sendable {
    public var dateTimeOriginal: String?
    public var latitude: Double?
    public var longitude: Double?
    public var subsecTimeOriginal: String?
    public init(dateTimeOriginal: String? = nil, latitude: Double? = nil, longitude: Double? = nil, subsecTimeOriginal: String? = nil) {
        self.dateTimeOriginal = dateTimeOriginal
        self.latitude = latitude
        self.longitude = longitude
        self.subsecTimeOriginal = subsecTimeOriginal
    }
}

public struct CurrentImageRenderPlan: Codable, Sendable {
    public var dimensions: PixelSize
    public var metadata: CurrentImageMetadata
    public var orientation: Int64
    public var transform: ImageTransform
    public init(dimensions: PixelSize, metadata: CurrentImageMetadata, orientation: Int64, transform: ImageTransform) {
        self.dimensions = dimensions
        self.metadata = metadata
        self.orientation = orientation
        self.transform = transform
    }
}

public struct CurrentImageRenderResult: Codable, Sendable {
    public var image: CurrentImageFacts
    public var metadata: CurrentImageMetadata
    public init(image: CurrentImageFacts, metadata: CurrentImageMetadata) {
        self.image = image
        self.metadata = metadata
    }
}

public struct CurrentMediaExport: Codable, Sendable {
    public var asset: StoredAsset
    public var files: [CurrentMediaFile]
    public var freshAsset: StoredAsset
    public var inputAudioTracks: Int64
    public var inputDurationMs: Int64
    public var inputVideoTracks: Int64
    public var kind: PlaybackKind
    public var locationRemoved: Bool
    public init(asset: StoredAsset, files: [CurrentMediaFile] = [], freshAsset: StoredAsset, inputAudioTracks: Int64, inputDurationMs: Int64, inputVideoTracks: Int64, kind: PlaybackKind, locationRemoved: Bool) {
        self.asset = asset
        self.files = files
        self.freshAsset = freshAsset
        self.inputAudioTracks = inputAudioTracks
        self.inputDurationMs = inputDurationMs
        self.inputVideoTracks = inputVideoTracks
        self.kind = kind
        self.locationRemoved = locationRemoved
    }
}

public struct CurrentMediaFile: Codable, Sendable {
    public var audioTracks: Int64
    public var contentIdentifier: String?
    public var durationMs: Int64
    public var hasLocation: Bool
    public var hasStillImageTime: Bool
    public var image: CurrentImageFacts?
    public var metadataTracks: Int64
    public var onlyPairMetadata: Bool
    public var path: String
    public var role: ResourceRole
    public var videoTracks: Int64
    public init(audioTracks: Int64, contentIdentifier: String? = nil, durationMs: Int64, hasLocation: Bool, hasStillImageTime: Bool, image: CurrentImageFacts? = nil, metadataTracks: Int64, onlyPairMetadata: Bool, path: String, role: ResourceRole, videoTracks: Int64) {
        self.audioTracks = audioTracks
        self.contentIdentifier = contentIdentifier
        self.durationMs = durationMs
        self.hasLocation = hasLocation
        self.hasStillImageTime = hasStillImageTime
        self.image = image
        self.metadataTracks = metadataTracks
        self.onlyPairMetadata = onlyPairMetadata
        self.path = path
        self.role = role
        self.videoTracks = videoTracks
    }
}

public struct CurrentMovieOutput: Codable, Sendable {
    public var file: CurrentMediaFile
    public var inputAudioTracks: Int64
    public var inputDurationMs: Int64
    public var inputVideoTracks: Int64
    public init(file: CurrentMediaFile, inputAudioTracks: Int64, inputDurationMs: Int64, inputVideoTracks: Int64) {
        self.file = file
        self.inputAudioTracks = inputAudioTracks
        self.inputDurationMs = inputDurationMs
        self.inputVideoTracks = inputVideoTracks
    }
}

public struct Cursor: Codable, Sendable {
    public var id: Int64
    public var instant: Double?
    public var name: String?
    public var ordinal: Int64?
    public init(id: Int64, instant: Double? = nil, name: String? = nil, ordinal: Int64? = nil) {
        self.id = id
        self.instant = instant
        self.name = name
        self.ordinal = ordinal
    }
}

public struct DateSection: Codable, Sendable {
    public var anchors: [Cursor]
    public var count: Int64
    public var key: Int64?
    public var start: Cursor
    public init(anchors: [Cursor] = [], count: Int64, key: Int64? = nil, start: Cursor) {
        self.anchors = anchors
        self.count = count
        self.key = key
        self.start = start
    }
}

public struct DateSections: Codable, Sendable {
    public var after: Cursor?
    public var grouping: Grouping
    public var limit: Int64
    public var spec: BrowserOptions
    public init(after: Cursor? = nil, grouping: Grouping, limit: Int64, spec: BrowserOptions) {
        self.after = after
        self.grouping = grouping
        self.limit = limit
        self.spec = spec
    }
}

public struct Dependency: Codable, Sendable {
    public var after: String
    public var before: String
    public init(after: String, before: String) {
        self.after = after
        self.before = before
    }
    private enum CodingKeys: String, CodingKey { case after, before }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["after", "before"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        after = try values.decode(String.self, forKey: .after)
        before = try values.decode(String.self, forKey: .before)
    }
}

public enum DescriptionIssue: String, Codable, CaseIterable, Sendable {
    case `unread`
    case `varies`
    case `truncated`
}

public enum Direction: String, Codable, CaseIterable, Sendable {
    case `lock`
    case `restore`
    case `reposition`
}

public struct Edge: Codable, Sendable {
    public var id: String
    public var motionResource: String
    public var parentResource: String
    public var selectionId: String
    public init(id: String, motionResource: String, parentResource: String, selectionId: String) {
        self.id = id
        self.motionResource = motionResource
        self.parentResource = parentResource
        self.selectionId = selectionId
    }
    private enum CodingKeys: String, CodingKey { case id, motionResource, parentResource, selectionId }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["id", "motionResource", "parentResource", "selectionId"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        id = try values.decode(String.self, forKey: .id)
        motionResource = try values.decode(String.self, forKey: .motionResource)
        parentResource = try values.decode(String.self, forKey: .parentResource)
        selectionId = try values.decode(String.self, forKey: .selectionId)
    }
}

public struct EditClipboard: Codable, Sendable {
    public var dimensions: PixelSize
    public var options: EditCopyOptions
    public var sourceKey: AssetKey?
    public var sourceName: String
    public var transform: ImageTransform
    public init(dimensions: PixelSize, options: EditCopyOptions, sourceKey: AssetKey? = nil, sourceName: String, transform: ImageTransform) {
        self.dimensions = dimensions
        self.options = options
        self.sourceKey = sourceKey
        self.sourceName = sourceName
        self.transform = transform
    }
}

public struct EditCommand: Codable, Sendable {
    public var color: ColorAdjustments?
    public var crop: PixelCrop?
    public var kind: EditCommandKind
    public init(color: ColorAdjustments? = nil, crop: PixelCrop? = nil, kind: EditCommandKind) {
        self.color = color
        self.crop = crop
        self.kind = kind
    }
}

public enum EditCommandKind: String, Codable, CaseIterable, Sendable {
    case `rotateClockwise`
    case `mirrorHorizontal`
    case `mirrorVertical`
    case `crop`
    case `setColor`
    case `undo`
    case `redo`
    case `resetDraft`
}

public struct EditCopyOptions: Codable, Sendable {
    public var adjustments: Bool
    public var filter: Bool
    public var geometry: Bool
    public init(adjustments: Bool, filter: Bool, geometry: Bool) {
        self.adjustments = adjustments
        self.filter = filter
        self.geometry = geometry
    }
}

public struct EditDraftRequest: Codable, Sendable {
    public var command: EditCommand?
    public var draft: ImageEditDraft
    public init(command: EditCommand? = nil, draft: ImageEditDraft) {
        self.command = command
        self.draft = draft
    }
}

public struct EditingSourceCheck: Codable, Sendable {
    public var expected: StoredAsset
    public var fresh: StoredAsset
    public init(expected: StoredAsset, fresh: StoredAsset) {
        self.expected = expected
        self.fresh = fresh
    }
}

public struct EditingTarget: Codable, Sendable {
    public var disabledReason: String?
    public var key: AssetKey
    public var name: String
    public init(disabledReason: String? = nil, key: AssetKey, name: String) {
        self.disabledReason = disabledReason
        self.key = key
        self.name = name
    }
}

public struct EmbeddingInput: Codable, Sendable {
    public var jobId: String
    public var vector: [Double]
    public init(jobId: String, vector: [Double] = []) {
        self.jobId = jobId
        self.vector = vector
    }
}

public struct EmbeddingJob: Codable, Sendable {
    public var asset: StoredAsset
    public var generation: Int64
    public var id: String
    public var model: AnalysisModel
    public var modelKey: String
    public init(asset: StoredAsset, generation: Int64, id: String, model: AnalysisModel, modelKey: String) {
        self.asset = asset
        self.generation = generation
        self.id = id
        self.model = model
        self.modelKey = modelKey
    }
}

public struct Fact: Codable, Sendable {
    public var checksum: String
    public var forward: Forward
    public var key: AssetKey
    public var media: Media
    public var offline: Bool
    public var ownerId: String
    public var placement: Placement
    public var revision: String
    public var trashed: Bool
    public var unstacked: Bool
    public init(checksum: String, forward: Forward, key: AssetKey, media: Media, offline: Bool, ownerId: String, placement: Placement, revision: String, trashed: Bool, unstacked: Bool) {
        self.checksum = checksum
        self.forward = forward
        self.key = key
        self.media = media
        self.offline = offline
        self.ownerId = ownerId
        self.placement = placement
        self.revision = revision
        self.trashed = trashed
        self.unstacked = unstacked
    }
    private enum CodingKeys: String, CodingKey { case checksum, forward, key, media, offline, ownerId, placement, revision, trashed, unstacked }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["checksum", "forward", "key", "media", "offline", "ownerId", "placement", "revision", "trashed", "unstacked"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        checksum = try values.decode(String.self, forKey: .checksum)
        forward = try values.decode(Forward.self, forKey: .forward)
        key = try values.decode(AssetKey.self, forKey: .key)
        media = try values.decode(Media.self, forKey: .media)
        offline = try values.decode(Bool.self, forKey: .offline)
        ownerId = try values.decode(String.self, forKey: .ownerId)
        placement = try values.decode(Placement.self, forKey: .placement)
        revision = try values.decode(String.self, forKey: .revision)
        trashed = try values.decode(Bool.self, forKey: .trashed)
        unstacked = try values.decode(Bool.self, forKey: .unstacked)
    }
}

public struct FileSignature: Codable, Sendable {
    public var bytes: Int64
    public var sha256: String
    public init(bytes: Int64, sha256: String) {
        self.bytes = bytes
        self.sha256 = sha256
    }
}

public enum Forward: Codable, Sendable {
    case `unlinked`
    case `linked`(AssetKey)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "unlinked":
            try requireSchemaKeys(decoder, allowed: ["type"])
            self = .unlinked
        case "linked":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .linked(try values.decode(AssetKey.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .unlinked:
            try values.encode("unlinked", forKey: .type)
        case let .linked(data):
            try values.encode("linked", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct GalleryDestination: Codable, Sendable {
    public var host: String?
    public var key: GalleryDestinationKey
    public var label: String?
    public init(host: String? = nil, key: GalleryDestinationKey, label: String? = nil) {
        self.host = host
        self.key = key
        self.label = label
    }
}

public struct GalleryDestinationKey: Codable, Sendable {
    public var provider: Provider
    public var scope: String
    public init(provider: Provider, scope: String) {
        self.provider = provider
        self.scope = scope
    }
}

public struct GalleryLayout: Codable, Sendable {
    public var grouping: Grouping
    public var spec: BrowserOptions
    public init(grouping: Grouping, spec: BrowserOptions) {
        self.grouping = grouping
        self.spec = spec
    }
}

public struct GalleryPage: Codable, Sendable {
    public var anchor: Cursor
    public var grouping: Grouping
    public var limit: Int64
    public var section: Int64?
    public var skip: Int64
    public var spec: BrowserOptions
    public init(anchor: Cursor, grouping: Grouping, limit: Int64, section: Int64? = nil, skip: Int64, spec: BrowserOptions) {
        self.anchor = anchor
        self.grouping = grouping
        self.limit = limit
        self.section = section
        self.skip = skip
        self.spec = spec
    }
}

public enum Grouping: String, Codable, CaseIterable, Sendable {
    case `all`
    case `days`
    case `months`
    case `years`
}

public struct HashResult: Codable, Sendable {
    public var sha1: String
    public var signature: FileSignature
    public init(sha1: String, signature: FileSignature) {
        self.sha1 = sha1
        self.signature = signature
    }
}

public struct HintProgress: Codable, Sendable {
    public var after: Int64
    public var consecutive_failures: Int64
    public var deferred: Int64
    public var finished: Bool
    public var matched: Int64
    public var scope: String
    public var visited: Int64
    public init(after: Int64, consecutive_failures: Int64, deferred: Int64, finished: Bool, matched: Int64, scope: String, visited: Int64) {
        self.after = after
        self.consecutive_failures = consecutive_failures
        self.deferred = deferred
        self.finished = finished
        self.matched = matched
        self.scope = scope
        self.visited = visited
    }
}

public enum HistoryFamily: String, Codable, CaseIterable, Sendable {
    case `import`
    case `metadata`
    case `live`
    case `closure`
    case `amazon`
    case `immichVisibility`
    case `appleVisibility`
    case `editPaste`
    case `pendingUpload`
    case `uploadIntent`
    case `trash`
    case `appleTrash`
}

public enum HistoryRecord: Codable, Sendable {
    case `import`(ImportJournal)
    case `metadata`(MetadataRecord)
    case `live`(Batch)
    case `closure`(UnstartedClosure)
    case `amazon`(AmazonUploadRecord)
    case `immichVisibility`(ImmichVisibilityOperation)
    case `appleVisibility`(AppleVisibilityOperation)
    case `editPaste`(PendingEditPaste)
    case `pendingUpload`(PendingUpload)
    case `uploadIntent`(UploadIntent)
    case `trash`(TrashOperation)
    case `appleTrash`(AppleTrashSummary)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "import":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .import(try values.decode(ImportJournal.self, forKey: .data))
        case "metadata":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .metadata(try values.decode(MetadataRecord.self, forKey: .data))
        case "live":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .live(try values.decode(Batch.self, forKey: .data))
        case "closure":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .closure(try values.decode(UnstartedClosure.self, forKey: .data))
        case "amazon":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .amazon(try values.decode(AmazonUploadRecord.self, forKey: .data))
        case "immichVisibility":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .immichVisibility(try values.decode(ImmichVisibilityOperation.self, forKey: .data))
        case "appleVisibility":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .appleVisibility(try values.decode(AppleVisibilityOperation.self, forKey: .data))
        case "editPaste":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .editPaste(try values.decode(PendingEditPaste.self, forKey: .data))
        case "pendingUpload":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .pendingUpload(try values.decode(PendingUpload.self, forKey: .data))
        case "uploadIntent":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .uploadIntent(try values.decode(UploadIntent.self, forKey: .data))
        case "trash":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .trash(try values.decode(TrashOperation.self, forKey: .data))
        case "appleTrash":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .appleTrash(try values.decode(AppleTrashSummary.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .import(data):
            try values.encode("import", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .metadata(data):
            try values.encode("metadata", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .live(data):
            try values.encode("live", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .closure(data):
            try values.encode("closure", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .amazon(data):
            try values.encode("amazon", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .immichVisibility(data):
            try values.encode("immichVisibility", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .appleVisibility(data):
            try values.encode("appleVisibility", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .editPaste(data):
            try values.encode("editPaste", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .pendingUpload(data):
            try values.encode("pendingUpload", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .uploadIntent(data):
            try values.encode("uploadIntent", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .trash(data):
            try values.encode("trash", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .appleTrash(data):
            try values.encode("appleTrash", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct HttpRequest: Codable, Sendable {
    public var body: JSONValue
    public var downloadByteLimit: Int64?
    public var downloadPath: String?
    public var fields: [String: String]
    public var files: [UploadPart]
    public var headers: [String: String]
    public var immichArchiveAuthorization: ImmichArchiveAuthorization?
    public var immichVisibilityAuthorization: ImmichVisibilityAuthorization?
    public var jsonTextResponse: Bool?
    public var method: String
    public var ordinaryContentAuthorization: OrdinaryContentAuthorization?
    public var url: String
    public init(body: JSONValue, downloadByteLimit: Int64? = nil, downloadPath: String? = nil, fields: [String: String] = [:], files: [UploadPart] = [], headers: [String: String] = [:], immichArchiveAuthorization: ImmichArchiveAuthorization? = nil, immichVisibilityAuthorization: ImmichVisibilityAuthorization? = nil, jsonTextResponse: Bool? = nil, method: String, ordinaryContentAuthorization: OrdinaryContentAuthorization? = nil, url: String) {
        self.body = body
        self.downloadByteLimit = downloadByteLimit
        self.downloadPath = downloadPath
        self.fields = fields
        self.files = files
        self.headers = headers
        self.immichArchiveAuthorization = immichArchiveAuthorization
        self.immichVisibilityAuthorization = immichVisibilityAuthorization
        self.jsonTextResponse = jsonTextResponse
        self.method = method
        self.ordinaryContentAuthorization = ordinaryContentAuthorization
        self.url = url
    }
}

public struct HttpResponse: Codable, Sendable {
    public var body: JSONValue
    public var path: String?
    public var status: Int64
    public init(body: JSONValue, path: String? = nil, status: Int64) {
        self.body = body
        self.path = path
        self.status = status
    }
}

public enum ImageColorFilter: String, Codable, CaseIterable, Sendable {
    case `original`
    case `mono`
    case `noir`
    case `sepia`
}

public struct ImageEditDraft: Codable, Sendable {
    public var cursor: Int64
    public var dimensions: PixelSize
    public var history: [ImageTransform]
    public var initial: ImageTransform
    public init(cursor: Int64, dimensions: PixelSize, history: [ImageTransform] = [], initial: ImageTransform) {
        self.cursor = cursor
        self.dimensions = dimensions
        self.history = history
        self.initial = initial
    }
}

public struct ImageEditPresentation: Codable, Sendable {
    public var base: AdjustmentBase
    public var draft: ImageEditDraft
    public var name: String
    public var orientation: Int64
    public var outputFormat: RenderFormat
    public var path: String
    public init(base: AdjustmentBase, draft: ImageEditDraft, name: String, orientation: Int64, outputFormat: RenderFormat, path: String) {
        self.base = base
        self.draft = draft
        self.name = name
        self.orientation = orientation
        self.outputFormat = outputFormat
        self.path = path
    }
}

public struct ImageEditState: Codable, Sendable {
    public var canRedo: Bool
    public var canSave: Bool
    public var canUndo: Bool
    public var colorControls: [ColorControlSpec]
    public var draft: ImageEditDraft
    public var outputSize: PixelSize
    public var transform: ImageTransform
    public init(canRedo: Bool, canSave: Bool, canUndo: Bool, colorControls: [ColorControlSpec] = [], draft: ImageEditDraft, outputSize: PixelSize, transform: ImageTransform) {
        self.canRedo = canRedo
        self.canSave = canSave
        self.canUndo = canUndo
        self.colorControls = colorControls
        self.draft = draft
        self.outputSize = outputSize
        self.transform = transform
    }
}

public struct ImageEncodingFacts: Codable, Sendable {
    public var hasAlpha: Bool
    public var hasColorSpace: Bool
    public var hdr: Bool
    public var orientation: Int64
    public var rawDimensions: PixelSize
    public init(hasAlpha: Bool, hasColorSpace: Bool, hdr: Bool, orientation: Int64, rawDimensions: PixelSize) {
        self.hasAlpha = hasAlpha
        self.hasColorSpace = hasColorSpace
        self.hdr = hdr
        self.orientation = orientation
        self.rawDimensions = rawDimensions
    }
}

public struct ImageRenderPlan: Codable, Sendable {
    public var adjustment: AppleAdjustment
    public var dimensions: PixelSize
    public var orientation: Int64
    public var outputFormat: RenderFormat
    public var transform: ImageTransform
    public init(adjustment: AppleAdjustment, dimensions: PixelSize, orientation: Int64, outputFormat: RenderFormat, transform: ImageTransform) {
        self.adjustment = adjustment
        self.dimensions = dimensions
        self.orientation = orientation
        self.outputFormat = outputFormat
        self.transform = transform
    }
    private enum CodingKeys: String, CodingKey { case adjustment, dimensions, orientation, outputFormat, transform }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["adjustment", "dimensions", "orientation", "outputFormat", "transform"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        adjustment = try values.decode(AppleAdjustment.self, forKey: .adjustment)
        dimensions = try values.decode(PixelSize.self, forKey: .dimensions)
        orientation = try values.decode(Int64.self, forKey: .orientation)
        outputFormat = try values.decode(RenderFormat.self, forKey: .outputFormat)
        transform = try values.decode(ImageTransform.self, forKey: .transform)
    }
}

public struct ImageTransform: Codable, Sendable {
    public var clockwiseQuarterTurns: Int64
    public var color: ColorAdjustments
    public var crop: PixelCrop
    public var flipHorizontal: Bool
    public init(clockwiseQuarterTurns: Int64, color: ColorAdjustments, crop: PixelCrop, flipHorizontal: Bool) {
        self.clockwiseQuarterTurns = clockwiseQuarterTurns
        self.color = color
        self.crop = crop
        self.flipHorizontal = flipHorizontal
    }
    private enum CodingKeys: String, CodingKey { case clockwiseQuarterTurns, color, crop, flipHorizontal }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["clockwiseQuarterTurns", "color", "crop", "flipHorizontal"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        clockwiseQuarterTurns = try values.decode(Int64.self, forKey: .clockwiseQuarterTurns)
        color = try values.decode(ColorAdjustments.self, forKey: .color)
        crop = try values.decode(PixelCrop.self, forKey: .crop)
        flipHorizontal = try values.decode(Bool.self, forKey: .flipHorizontal)
    }
}

public struct ImmichArchiveActionHint: Codable, Sendable {
    public var key: AssetKey
    public var reason: ImmichVisibilityUnsupportedReason?
    public var to: ImmichArchiveDestination?
    public init(key: AssetKey, reason: ImmichVisibilityUnsupportedReason? = nil, to: ImmichArchiveDestination? = nil) {
        self.key = key
        self.reason = reason
        self.to = to
    }
}

public struct ImmichArchiveAuthorization: Codable, Sendable {
    public var body: JSONValue
    public var generation: Int64
    public var key: AssetKey
    public var method: String
    public var operationID: String
    public var sceneID: String
    public var scope: String
    public var to: ImmichArchiveDestination
    public var url: String
    public init(body: JSONValue, generation: Int64, key: AssetKey, method: String, operationID: String, sceneID: String, scope: String, to: ImmichArchiveDestination, url: String) {
        self.body = body
        self.generation = generation
        self.key = key
        self.method = method
        self.operationID = operationID
        self.sceneID = sceneID
        self.scope = scope
        self.to = to
        self.url = url
    }
}

public enum ImmichArchiveDestination: String, Codable, CaseIterable, Sendable {
    case `timeline`
    case `archive`
}

public struct ImmichArchivePrompt: Codable, Sendable {
    public var from: ImmichArchiveDestination
    public var generation: Int64
    public var operationID: String
    public var sceneID: String
    public var to: ImmichArchiveDestination
    public init(from: ImmichArchiveDestination, generation: Int64, operationID: String, sceneID: String, to: ImmichArchiveDestination) {
        self.from = from
        self.generation = generation
        self.operationID = operationID
        self.sceneID = sceneID
        self.to = to
    }
}

public struct ImmichArchiveSummary: Codable, Sendable {
    public var from: ImmichArchiveDestination
    public var observation: ImmichArchiveDestination?
    public var outcome: VisibilityOutcome
    public var recordID: String
    public var to: ImmichArchiveDestination
    public init(from: ImmichArchiveDestination, observation: ImmichArchiveDestination? = nil, outcome: VisibilityOutcome, recordID: String, to: ImmichArchiveDestination) {
        self.from = from
        self.observation = observation
        self.outcome = outcome
        self.recordID = recordID
        self.to = to
    }
}

public struct ImmichArchiveView: Codable, Sendable {
    public var activeOperation: ImmichArchiveAuthorization?
    public var canRecover: Bool
    public var connected: Bool
    public var generation: Int64
    public var history: [ImmichArchiveSummary]?
    public var historyNext: Int64?
    public var historyOlder: Bool
    public var persistenceUncertain: Bool
    public var sceneID: String?
    public var status: String?
    public init(activeOperation: ImmichArchiveAuthorization? = nil, canRecover: Bool, connected: Bool, generation: Int64, history: [ImmichArchiveSummary]? = [], historyNext: Int64? = nil, historyOlder: Bool, persistenceUncertain: Bool, sceneID: String? = nil, status: String? = nil) {
        self.activeOperation = activeOperation
        self.canRecover = canRecover
        self.connected = connected
        self.generation = generation
        self.history = history
        self.historyNext = historyNext
        self.historyOlder = historyOlder
        self.persistenceUncertain = persistenceUncertain
        self.sceneID = sceneID
        self.status = status
    }
}

public struct ImmichConnection: Codable, Sendable {
    public var scope: String
    public var settings: ConnectionSettings
    public var version: Version
    public init(scope: String, settings: ConnectionSettings, version: Version) {
        self.scope = scope
        self.settings = settings
        self.version = version
    }
}

public struct ImmichLiveResourcePlan: Codable, Sendable {
    public var additionalParents: LiveParentObservation
    public var planID: String
    public var readTargets: [LiveResourceReadFact]
    public init(additionalParents: LiveParentObservation, planID: String, readTargets: [LiveResourceReadFact] = []) {
        self.additionalParents = additionalParents
        self.planID = planID
        self.readTargets = readTargets
    }
}

public struct ImmichLiveResourcesView: Codable, Sendable {
    public var error: String?
    public var pending: Bool
    public var plan: ImmichLiveResourcePlan?
    public var requestID: String
    public init(error: String? = nil, pending: Bool, plan: ImmichLiveResourcePlan? = nil, requestID: String) {
        self.error = error
        self.pending = pending
        self.plan = plan
        self.requestID = requestID
    }
}

public struct ImmichLockedEntry: Codable, Sendable {
    public var asset: StoredAsset
    public var canPlayVideo: Bool
    public var id: String
    public var liveDiscovery: ImmichLockedLiveDiscovery
    public var visibilityAction: ImmichVisibilityActionHint
    public init(asset: StoredAsset, canPlayVideo: Bool = false, id: String, liveDiscovery: ImmichLockedLiveDiscovery, visibilityAction: ImmichVisibilityActionHint) {
        self.asset = asset
        self.canPlayVideo = canPlayVideo
        self.id = id
        self.liveDiscovery = liveDiscovery
        self.visibilityAction = visibilityAction
    }
}

public struct ImmichLockedImageAccess: Codable, Sendable {
    public var entryID: String
    public var generation: Int64
    public var grantID: String
    public var requestID: String
    public var sceneID: String
    public var stagedID: String
    public init(entryID: String, generation: Int64, grantID: String, requestID: String, sceneID: String, stagedID: String) {
        self.entryID = entryID
        self.generation = generation
        self.grantID = grantID
        self.requestID = requestID
        self.sceneID = sceneID
        self.stagedID = stagedID
    }
}

public struct ImmichLockedImageAuthority: Codable, Sendable {
    public var entryID: String
    public var grantID: String
    public var request: HttpRequest
    public init(entryID: String, grantID: String, request: HttpRequest) {
        self.entryID = entryID
        self.grantID = grantID
        self.request = request
    }
    private enum CodingKeys: String, CodingKey { case entryID, grantID, request }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["entryID", "grantID", "request"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        entryID = try values.decode(String.self, forKey: .entryID)
        grantID = try values.decode(String.self, forKey: .grantID)
        request = try values.decode(HttpRequest.self, forKey: .request)
    }
}

public struct ImmichLockedLiveAcquisitionState: Codable, Sendable {
    public var acknowledgedLeaseID: Int64
    public var initialLease: ImmichLockedVideoAcquisitionLease
    public var lease: ImmichLockedVideoAcquisitionLease
    public var pairLeaseID: String
    public var pending: ImmichLockedLivePending
    public init(acknowledgedLeaseID: Int64, initialLease: ImmichLockedVideoAcquisitionLease, lease: ImmichLockedVideoAcquisitionLease, pairLeaseID: String, pending: ImmichLockedLivePending) {
        self.acknowledgedLeaseID = acknowledgedLeaseID
        self.initialLease = initialLease
        self.lease = lease
        self.pairLeaseID = pairLeaseID
        self.pending = pending
    }
}

public enum ImmichLockedLiveDiscovery: String, Codable, CaseIterable, Sendable {
    case `unknown`
    case `observedLinked`
    case `observedUnlinked`
    case `unsupported`
}

public struct ImmichLockedLiveMember: Codable, Sendable {
    public var commitmentMode: ImmichLockedVideoCommitmentMode
    public var expectedBytes: Int64?
    public var expectedRevision: String
    public var expectedSha1: String
    public var initialClaimBytes: Int64
    public var key: AssetKey
    public var maxReceivedBytes: Int64
    public var role: ImmichLockedLiveRole
    public init(commitmentMode: ImmichLockedVideoCommitmentMode, expectedBytes: Int64? = nil, expectedRevision: String, expectedSha1: String, initialClaimBytes: Int64, key: AssetKey, maxReceivedBytes: Int64, role: ImmichLockedLiveRole) {
        self.commitmentMode = commitmentMode
        self.expectedBytes = expectedBytes
        self.expectedRevision = expectedRevision
        self.expectedSha1 = expectedSha1
        self.initialClaimBytes = initialClaimBytes
        self.key = key
        self.maxReceivedBytes = maxReceivedBytes
        self.role = role
    }
}

public struct ImmichLockedLiveOriginal: Codable, Sendable {
    public var acquisitionLeaseID: Int64
    public var pairLeaseID: String
    public var requestID: String
    public var role: ImmichLockedLiveRole
    public var sha1: String
    public var signature: FileSignature
    public init(acquisitionLeaseID: Int64, pairLeaseID: String, requestID: String, role: ImmichLockedLiveRole, sha1: String, signature: FileSignature) {
        self.acquisitionLeaseID = acquisitionLeaseID
        self.pairLeaseID = pairLeaseID
        self.requestID = requestID
        self.role = role
        self.sha1 = sha1
        self.signature = signature
    }
}

public struct ImmichLockedLivePending: Codable, Sendable {
    public var generation: Int64
    public var grantID: String
    public var motionKey: AssetKey
    public var parentKey: AssetKey
    public var phase: ImmichLockedLivePhase
    public var planID: String
    public var requestID: String
    public var sceneID: String
    public init(generation: Int64, grantID: String, motionKey: AssetKey, parentKey: AssetKey, phase: ImmichLockedLivePhase, planID: String, requestID: String, sceneID: String) {
        self.generation = generation
        self.grantID = grantID
        self.motionKey = motionKey
        self.parentKey = parentKey
        self.phase = phase
        self.planID = planID
        self.requestID = requestID
        self.sceneID = sceneID
    }
}

public enum ImmichLockedLivePhase: String, Codable, CaseIterable, Sendable {
    case `checking`
    case `acquiring`
    case `preparing`
    case `publishing`
}

public struct ImmichLockedLivePrepared: Codable, Sendable {
    public var acquisitionLeaseID: Int64
    public var pairLeaseID: String
    public var preparedID: String
    public var requestID: String
    public init(acquisitionLeaseID: Int64, pairLeaseID: String, preparedID: String, requestID: String) {
        self.acquisitionLeaseID = acquisitionLeaseID
        self.pairLeaseID = pairLeaseID
        self.preparedID = preparedID
        self.requestID = requestID
    }
}

public struct ImmichLockedLivePublication: Codable, Sendable {
    public var expectedAcquisitionLeaseID: Int64
    public var pairLeaseID: String
    public var pending: ImmichLockedLivePending
    public var preparedID: String
    public var publicationID: String
    public init(expectedAcquisitionLeaseID: Int64, pairLeaseID: String, pending: ImmichLockedLivePending, preparedID: String, publicationID: String) {
        self.expectedAcquisitionLeaseID = expectedAcquisitionLeaseID
        self.pairLeaseID = pairLeaseID
        self.pending = pending
        self.preparedID = preparedID
        self.publicationID = publicationID
    }
}

public struct ImmichLockedLiveRead: Codable, Sendable {
    public var request: HttpRequest
    public var role: ImmichLockedLiveRole
    public var ticket: ImmichLockedLiveTicket
    public init(request: HttpRequest, role: ImmichLockedLiveRole, ticket: ImmichLockedLiveTicket) {
        self.request = request
        self.role = role
        self.ticket = ticket
    }
}

public struct ImmichLockedLiveReleased: Codable, Sendable {
    public var pairLeaseID: String?
    public var pending: ImmichLockedLivePending
    public init(pairLeaseID: String? = nil, pending: ImmichLockedLivePending) {
        self.pairLeaseID = pairLeaseID
        self.pending = pending
    }
}

public struct ImmichLockedLiveRenewed: Codable, Sendable {
    public var leaseID: Int64
    public var pairLeaseID: String
    public var previousLeaseID: Int64
    public var requestID: String
    public init(leaseID: Int64, pairLeaseID: String, previousLeaseID: Int64, requestID: String) {
        self.leaseID = leaseID
        self.pairLeaseID = pairLeaseID
        self.previousLeaseID = previousLeaseID
        self.requestID = requestID
    }
}

public struct ImmichLockedLiveRepresentation: Codable, Sendable {
    public var maximumBytes: Int64
    public var name: String
    public init(maximumBytes: Int64, name: String) {
        self.maximumBytes = maximumBytes
        self.name = name
    }
}

public enum ImmichLockedLiveRole: String, Codable, CaseIterable, Sendable {
    case `parent`
    case `motion`
}

public struct ImmichLockedLiveStorageFacts: Codable, Sendable {
    public var representations: [ImmichLockedLiveRepresentation]
    public var storage: ImmichLockedVideoStorageFacts
    public init(representations: [ImmichLockedLiveRepresentation] = [], storage: ImmichLockedVideoStorageFacts) {
        self.representations = representations
        self.storage = storage
    }
}

public struct ImmichLockedLiveTicket: Codable, Sendable {
    public var acquisitionLease: ImmichLockedVideoAcquisitionLease
    public var displayLeaseID: Int64
    public var initialAcquisitionLease: ImmichLockedVideoAcquisitionLease
    public var members: [ImmichLockedLiveMember]
    public var minimumRemainingBytes: Int64
    public var pairDiskCeilingBytes: Int64
    public var pending: ImmichLockedLivePending
    public var representationReservationBytes: Int64
    public var representations: [ImmichLockedLiveRepresentation]
    public var storage: ImmichLockedVideoStorageFacts
    public var totalMaxReceivedBytes: Int64
    public init(acquisitionLease: ImmichLockedVideoAcquisitionLease, displayLeaseID: Int64, initialAcquisitionLease: ImmichLockedVideoAcquisitionLease, members: [ImmichLockedLiveMember] = [], minimumRemainingBytes: Int64, pairDiskCeilingBytes: Int64, pending: ImmichLockedLivePending, representationReservationBytes: Int64, representations: [ImmichLockedLiveRepresentation] = [], storage: ImmichLockedVideoStorageFacts, totalMaxReceivedBytes: Int64) {
        self.acquisitionLease = acquisitionLease
        self.displayLeaseID = displayLeaseID
        self.initialAcquisitionLease = initialAcquisitionLease
        self.members = members
        self.minimumRemainingBytes = minimumRemainingBytes
        self.pairDiskCeilingBytes = pairDiskCeilingBytes
        self.pending = pending
        self.representationReservationBytes = representationReservationBytes
        self.representations = representations
        self.storage = storage
        self.totalMaxReceivedBytes = totalMaxReceivedBytes
    }
}

public enum ImmichLockedState: String, Codable, CaseIterable, Sendable {
    case `locked`
    case `connecting`
    case `open`
}

public struct ImmichLockedVideoAccess: Codable, Sendable {
    public var pending: ImmichLockedVideoPending
    public var stagedID: String
    public init(pending: ImmichLockedVideoPending, stagedID: String) {
        self.pending = pending
        self.stagedID = stagedID
    }
}

public struct ImmichLockedVideoAcquisitionLease: Codable, Sendable, Equatable {
    public var deadlineUnixMilliseconds: Int64
    public var extensionMilliseconds: Int64
    public var leaseID: Int64
    public var remainingMilliseconds: Int64
    public init(deadlineUnixMilliseconds: Int64, extensionMilliseconds: Int64, leaseID: Int64, remainingMilliseconds: Int64) {
        self.deadlineUnixMilliseconds = deadlineUnixMilliseconds
        self.extensionMilliseconds = extensionMilliseconds
        self.leaseID = leaseID
        self.remainingMilliseconds = remainingMilliseconds
    }
}

public struct ImmichLockedVideoAcquisitionRenewed: Codable, Sendable {
    public var leaseID: Int64
    public var previousLeaseID: Int64
    public var requestID: String
    public var stagedID: String
    public init(leaseID: Int64, previousLeaseID: Int64, requestID: String, stagedID: String) {
        self.leaseID = leaseID
        self.previousLeaseID = previousLeaseID
        self.requestID = requestID
        self.stagedID = stagedID
    }
}

public struct ImmichLockedVideoAcquisitionState: Codable, Sendable {
    public var acknowledgedLeaseID: Int64
    public var initialLease: ImmichLockedVideoAcquisitionLease
    public var lease: ImmichLockedVideoAcquisitionLease
    public var pending: ImmichLockedVideoPending
    public var stagedID: String
    public init(acknowledgedLeaseID: Int64, initialLease: ImmichLockedVideoAcquisitionLease, lease: ImmichLockedVideoAcquisitionLease, pending: ImmichLockedVideoPending, stagedID: String) {
        self.acknowledgedLeaseID = acknowledgedLeaseID
        self.initialLease = initialLease
        self.lease = lease
        self.pending = pending
        self.stagedID = stagedID
    }
}

public enum ImmichLockedVideoCapacityClass: String, Codable, CaseIterable, Sendable {
    case `importantUsage`
    case `available`
}

public enum ImmichLockedVideoCommitmentMode: String, Codable, CaseIterable, Sendable {
    case `fullUpfront`
    case `incremental`
}

public struct ImmichLockedVideoPending: Codable, Sendable {
    public var entryID: String
    public var generation: Int64
    public var grantID: String
    public var key: AssetKey
    public var phase: ImmichLockedVideoPhase
    public var requestID: String
    public var sceneID: String
    public init(entryID: String, generation: Int64, grantID: String, key: AssetKey, phase: ImmichLockedVideoPhase, requestID: String, sceneID: String) {
        self.entryID = entryID
        self.generation = generation
        self.grantID = grantID
        self.key = key
        self.phase = phase
        self.requestID = requestID
        self.sceneID = sceneID
    }
}

public enum ImmichLockedVideoPhase: String, Codable, CaseIterable, Sendable {
    case `checking`
    case `acquiring`
    case `preparing`
}

public struct ImmichLockedVideoPrepared: Codable, Sendable {
    public var acquisitionLeaseID: Int64
    public var requestID: String
    public var stagedID: String
    public init(acquisitionLeaseID: Int64, requestID: String, stagedID: String) {
        self.acquisitionLeaseID = acquisitionLeaseID
        self.requestID = requestID
        self.stagedID = stagedID
    }
}

public struct ImmichLockedVideoResult: Codable, Sendable {
    public var acquisitionLeaseID: Int64
    public var requestID: String
    public var sha1: String
    public var signature: FileSignature
    public var stagedID: String
    public init(acquisitionLeaseID: Int64, requestID: String, sha1: String, signature: FileSignature, stagedID: String) {
        self.acquisitionLeaseID = acquisitionLeaseID
        self.requestID = requestID
        self.sha1 = sha1
        self.signature = signature
        self.stagedID = stagedID
    }
}

public struct ImmichLockedVideoStorageFacts: Codable, Sendable {
    public var allocationUnitBytes: Int64
    public var availableBytes: Int64
    public var capacityClass: ImmichLockedVideoCapacityClass
    public var deadlineUnixMilliseconds: Int64
    public var leaseID: String
    public var measurementNonce: String
    public var otherUnallocatedBytes: Int64
    public init(allocationUnitBytes: Int64, availableBytes: Int64, capacityClass: ImmichLockedVideoCapacityClass, deadlineUnixMilliseconds: Int64, leaseID: String, measurementNonce: String, otherUnallocatedBytes: Int64) {
        self.allocationUnitBytes = allocationUnitBytes
        self.availableBytes = availableBytes
        self.capacityClass = capacityClass
        self.deadlineUnixMilliseconds = deadlineUnixMilliseconds
        self.leaseID = leaseID
        self.measurementNonce = measurementNonce
        self.otherUnallocatedBytes = otherUnallocatedBytes
    }
}

public struct ImmichLockedVideoTicket: Codable, Sendable {
    public var acquisitionLease: ImmichLockedVideoAcquisitionLease
    public var commitmentMode: ImmichLockedVideoCommitmentMode
    public var deadlineUnixMilliseconds: Int64
    public var displayLeaseID: Int64
    public var expectedBytes: Int64?
    public var expectedRevision: String
    public var expectedSha1: String
    public var initialAcquisitionLease: ImmichLockedVideoAcquisitionLease
    public var maxReceivedBytes: Int64
    public var minimumRemainingBytes: Int64
    public var pending: ImmichLockedVideoPending
    public var request: HttpRequest
    public var storage: ImmichLockedVideoStorageFacts
    public init(acquisitionLease: ImmichLockedVideoAcquisitionLease, commitmentMode: ImmichLockedVideoCommitmentMode, deadlineUnixMilliseconds: Int64, displayLeaseID: Int64, expectedBytes: Int64? = nil, expectedRevision: String, expectedSha1: String, initialAcquisitionLease: ImmichLockedVideoAcquisitionLease, maxReceivedBytes: Int64, minimumRemainingBytes: Int64, pending: ImmichLockedVideoPending, request: HttpRequest, storage: ImmichLockedVideoStorageFacts) {
        self.acquisitionLease = acquisitionLease
        self.commitmentMode = commitmentMode
        self.deadlineUnixMilliseconds = deadlineUnixMilliseconds
        self.displayLeaseID = displayLeaseID
        self.expectedBytes = expectedBytes
        self.expectedRevision = expectedRevision
        self.expectedSha1 = expectedSha1
        self.initialAcquisitionLease = initialAcquisitionLease
        self.maxReceivedBytes = maxReceivedBytes
        self.minimumRemainingBytes = minimumRemainingBytes
        self.pending = pending
        self.request = request
        self.storage = storage
    }
}

public struct ImmichLockedView: Codable, Sendable {
    public var error: String?
    public var generation: Int64
    public var grantID: String?
    public var image: ImmichLockedImageAccess?
    public var leaseID: Int64
    public var live: ImmichLockedLivePublication?
    public var liveAcquisition: ImmichLockedLiveAcquisitionState?
    public var livePending: ImmichLockedLivePending?
    public var remoteLockConfirmed: Bool?
    public var sceneID: String?
    public var serverAddress: String?
    public var state: ImmichLockedState
    public var video: ImmichLockedVideoAccess?
    public var videoAcquisition: ImmichLockedVideoAcquisitionState?
    public var videoPending: ImmichLockedVideoPending?
    public init(error: String? = nil, generation: Int64, grantID: String? = nil, image: ImmichLockedImageAccess? = nil, leaseID: Int64, live: ImmichLockedLivePublication? = nil, liveAcquisition: ImmichLockedLiveAcquisitionState? = nil, livePending: ImmichLockedLivePending? = nil, remoteLockConfirmed: Bool? = nil, sceneID: String? = nil, serverAddress: String? = nil, state: ImmichLockedState, video: ImmichLockedVideoAccess? = nil, videoAcquisition: ImmichLockedVideoAcquisitionState? = nil, videoPending: ImmichLockedVideoPending? = nil) {
        self.error = error
        self.generation = generation
        self.grantID = grantID
        self.image = image
        self.leaseID = leaseID
        self.live = live
        self.liveAcquisition = liveAcquisition
        self.livePending = livePending
        self.remoteLockConfirmed = remoteLockConfirmed
        self.sceneID = sceneID
        self.serverAddress = serverAddress
        self.state = state
        self.video = video
        self.videoAcquisition = videoAcquisition
        self.videoPending = videoPending
    }
}

public struct ImmichStackMembership: Codable, Sendable {
    public var assetCount: Int64
    public var id: String
    public var primaryAssetId: String
    public init(assetCount: Int64, id: String, primaryAssetId: String) {
        self.assetCount = assetCount
        self.id = id
        self.primaryAssetId = primaryAssetId
    }
}

public enum ImmichStackState: String, Codable, CaseIterable, Sendable {
    case `unknown`
    case `unstacked`
    case `stacked`
}

public enum ImmichVisibility: String, Codable, CaseIterable, Sendable {
    case `timeline`
    case `archive`
    case `locked`
}

public struct ImmichVisibilityActionHint: Codable, Sendable {
    public var canLock: Bool
    public var canShowArchive: Bool
    public var canShowTimeline: Bool
    public var key: AssetKey
    public var reason: ImmichVisibilityUnsupportedReason?
    public var writeAvailability: ImmichVisibilityWriteAvailability
    public init(canLock: Bool, canShowArchive: Bool, canShowTimeline: Bool, key: AssetKey, reason: ImmichVisibilityUnsupportedReason? = nil, writeAvailability: ImmichVisibilityWriteAvailability) {
        self.canLock = canLock
        self.canShowArchive = canShowArchive
        self.canShowTimeline = canShowTimeline
        self.key = key
        self.reason = reason
        self.writeAvailability = writeAvailability
    }
}

public struct ImmichVisibilityAuthorization: Codable, Sendable {
    public var generation: Int64
    public var grantID: String
    public var operationID: String
    public var remainingMilliseconds: Int64
    public var sceneID: String
    public init(generation: Int64, grantID: String, operationID: String, remainingMilliseconds: Int64, sceneID: String) {
        self.generation = generation
        self.grantID = grantID
        self.operationID = operationID
        self.remainingMilliseconds = remainingMilliseconds
        self.sceneID = sceneID
    }
}

public struct ImmichVisibilityOperation: Codable, Sendable {
    public var albumMembershipObservation: AlbumMembershipObservation
    public var from: ImmichVisibility
    public var id: String
    public var key: AssetKey
    public var kind: ImmichVisibilityOperationKind
    public var observation: ImmichVisibility?
    public var outcome: VisibilityOutcome
    public var scope: String
    public var selectedObservation: SelectedVisibilityObservation?
    public var to: ImmichVisibility
    public var witnessDigest: String
    public init(albumMembershipObservation: AlbumMembershipObservation, from: ImmichVisibility, id: String, key: AssetKey, kind: ImmichVisibilityOperationKind, observation: ImmichVisibility? = nil, outcome: VisibilityOutcome, scope: String, selectedObservation: SelectedVisibilityObservation? = nil, to: ImmichVisibility, witnessDigest: String) {
        self.albumMembershipObservation = albumMembershipObservation
        self.from = from
        self.id = id
        self.key = key
        self.kind = kind
        self.observation = observation
        self.outcome = outcome
        self.scope = scope
        self.selectedObservation = selectedObservation
        self.to = to
        self.witnessDigest = witnessDigest
    }
}

public enum ImmichVisibilityOperationKind: String, Codable, CaseIterable, Sendable {
    case `lockedTransition`
    case `ordinaryArchive`
}

public struct ImmichVisibilityPrompt: Codable, Sendable {
    public var from: ImmichVisibility
    public var generation: Int64
    public var grantID: String
    public var noAutomaticAlbumRestore: Bool
    public var operationID: String
    public var removesAllAlbumMembership: Bool
    public var sceneID: String
    public var to: ImmichVisibility
    public init(from: ImmichVisibility, generation: Int64, grantID: String, noAutomaticAlbumRestore: Bool, operationID: String, removesAllAlbumMembership: Bool, sceneID: String, to: ImmichVisibility) {
        self.from = from
        self.generation = generation
        self.grantID = grantID
        self.noAutomaticAlbumRestore = noAutomaticAlbumRestore
        self.operationID = operationID
        self.removesAllAlbumMembership = removesAllAlbumMembership
        self.sceneID = sceneID
        self.to = to
    }
}

public struct ImmichVisibilitySummary: Codable, Sendable {
    public var albumMembershipObservation: AlbumMembershipObservation
    public var from: ImmichVisibility
    public var observation: ImmichVisibility?
    public var outcome: VisibilityOutcome
    public var recordID: String
    public var selectedObservation: SelectedVisibilitySummary?
    public var to: ImmichVisibility
    public init(albumMembershipObservation: AlbumMembershipObservation, from: ImmichVisibility, observation: ImmichVisibility? = nil, outcome: VisibilityOutcome, recordID: String, selectedObservation: SelectedVisibilitySummary? = nil, to: ImmichVisibility) {
        self.albumMembershipObservation = albumMembershipObservation
        self.from = from
        self.observation = observation
        self.outcome = outcome
        self.recordID = recordID
        self.selectedObservation = selectedObservation
        self.to = to
    }
}

public enum ImmichVisibilityUnsupportedReason: String, Codable, CaseIterable, Sendable {
    case `live`
    case `video`
    case `stack`
    case `unknown`
    case `unavailable`
}

public struct ImmichVisibilityView: Codable, Sendable {
    public var canRecover: Bool
    public var history: [ImmichVisibilitySummary]?
    public var historyNext: Int64?
    public var historyOlder: Bool
    public var persistenceUncertain: Bool
    public var sceneID: String?
    public var status: String?
    public init(canRecover: Bool, history: [ImmichVisibilitySummary]? = [], historyNext: Int64? = nil, historyOlder: Bool, persistenceUncertain: Bool, sceneID: String? = nil, status: String? = nil) {
        self.canRecover = canRecover
        self.history = history
        self.historyNext = historyNext
        self.historyOlder = historyOlder
        self.persistenceUncertain = persistenceUncertain
        self.sceneID = sceneID
        self.status = status
    }
}

public enum ImmichVisibilityWriteAvailability: String, Codable, CaseIterable, Sendable {
    case `verificationRequired`
    case `supported`
    case `unsupported`
}

public struct ImportItem: Codable, Sendable {
    public var id: String
    public var metadata: ImportMetadata
    public var resources: [StagedResource]
    public init(id: String, metadata: ImportMetadata, resources: [StagedResource] = []) {
        self.id = id
        self.metadata = metadata
        self.resources = resources
    }
    private enum CodingKeys: String, CodingKey { case id, metadata, resources }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["id", "metadata", "resources"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        id = try values.decode(String.self, forKey: .id)
        metadata = try values.decode(ImportMetadata.self, forKey: .metadata)
        resources = try values.decode([StagedResource].self, forKey: .resources)
    }
}

public struct ImportJournal: Codable, Sendable {
    public var created: Bool?
    public var createdAt: Date
    public var destination: Provider
    public var destinationKeys: [AssetKey]
    public var destinationScope: String
    public var id: String
    public var item: ImportItem
    public var phase: ImportPhase
    public var purpose: ImportPurpose
    public var sourceKeys: [AssetKey]
    public var stagingOperation: String
    public init(created: Bool? = nil, createdAt: Date, destination: Provider, destinationKeys: [AssetKey] = [], destinationScope: String, id: String, item: ImportItem, phase: ImportPhase, purpose: ImportPurpose, sourceKeys: [AssetKey] = [], stagingOperation: String) {
        self.created = created
        self.createdAt = createdAt
        self.destination = destination
        self.destinationKeys = destinationKeys
        self.destinationScope = destinationScope
        self.id = id
        self.item = item
        self.phase = phase
        self.purpose = purpose
        self.sourceKeys = sourceKeys
        self.stagingOperation = stagingOperation
    }
    private enum CodingKeys: String, CodingKey { case created, createdAt, destination, destinationKeys, destinationScope, id, item, phase, purpose, sourceKeys, stagingOperation }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["created", "createdAt", "destination", "destinationKeys", "destinationScope", "id", "item", "phase", "purpose", "sourceKeys", "stagingOperation"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        created = try values.decodeIfPresent(Bool.self, forKey: .created)
        createdAt = try values.decode(Date.self, forKey: .createdAt)
        destination = try values.decode(Provider.self, forKey: .destination)
        destinationKeys = try values.decode([AssetKey].self, forKey: .destinationKeys)
        destinationScope = try values.decode(String.self, forKey: .destinationScope)
        id = try values.decode(String.self, forKey: .id)
        item = try values.decode(ImportItem.self, forKey: .item)
        phase = try values.decode(ImportPhase.self, forKey: .phase)
        purpose = try values.decode(ImportPurpose.self, forKey: .purpose)
        sourceKeys = try values.decode([AssetKey].self, forKey: .sourceKeys)
        stagingOperation = try values.decode(String.self, forKey: .stagingOperation)
    }
}

public struct ImportMetadata: Codable, Sendable {
    public var capturedAt: String?
    public var favorite: Bool
    public var latitude: Double?
    public var longitude: Double?
    public init(capturedAt: String? = nil, favorite: Bool, latitude: Double? = nil, longitude: Double? = nil) {
        self.capturedAt = capturedAt
        self.favorite = favorite
        self.latitude = latitude
        self.longitude = longitude
    }
    private enum CodingKeys: String, CodingKey { case capturedAt, favorite, latitude, longitude }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["capturedAt", "favorite", "latitude", "longitude"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        capturedAt = try values.decodeIfPresent(String.self, forKey: .capturedAt)
        favorite = try values.decode(Bool.self, forKey: .favorite)
        latitude = try values.decodeIfPresent(Double.self, forKey: .latitude)
        longitude = try values.decodeIfPresent(Double.self, forKey: .longitude)
    }
}

public struct ImportNotice: Codable, Sendable {
    public var canInspect: Bool
    public var id: String
    public var phase: ImportPhase
    public init(canInspect: Bool, id: String, phase: ImportPhase) {
        self.canInspect = canInspect
        self.id = id
        self.phase = phase
    }
}

public enum ImportPhase: String, Codable, CaseIterable, Sendable {
    case `prepared`
    case `submitting`
    case `verified`
    case `alreadyPresent`
    case `uncertain`
    case `cancelled`
}

public enum ImportPurpose: String, Codable, CaseIterable, Sendable {
    case `external`
    case `duplicateOriginal`
    case `duplicateCurrent`
}

public struct ImportReadback: Codable, Sendable {
    public var id: String
    public var keys: [AssetKey]
    public var operation: String
    public init(id: String, keys: [AssetKey] = [], operation: String) {
        self.id = id
        self.keys = keys
        self.operation = operation
    }
}

public struct IndexExport: Codable, Sendable {
    public var after: Int64
    public init(after: Int64) {
        self.after = after
    }
}

public struct IndexPage: Codable, Sendable {
    public var more: Int64?
    public var reused: Int64
    public var rows: [IndexTicket]
    public init(more: Int64? = nil, reused: Int64, rows: [IndexTicket] = []) {
        self.more = more
        self.reused = reused
        self.rows = rows
    }
}

public struct IndexTicket: Codable, Sendable {
    public var local: String
    public var stamp: String
    public init(local: String, stamp: String) {
        self.local = local
        self.stamp = stamp
    }
}

public struct InferenceSelection: Codable, Sendable {
    public var analysis: AnalysisStatus?
    public var inference: InferenceStatus?
    public var model: AnalysisModel
    public init(analysis: AnalysisStatus? = nil, inference: InferenceStatus? = nil, model: AnalysisModel) {
        self.analysis = analysis
        self.inference = inference
        self.model = model
    }
}

public struct InferenceSpec: Codable, Sendable {
    public var canaryEmbedding: [Double]
    public var canaryMinCosine: Double
    public var imageEdge: Int64
    public var imageTokens: Int64
    public var maxPatches: Int64
    public var model: AnalysisModel
    public var modelDirectory: String
    public var patchSize: Int64
    public var poolingKernel: Int64
    public var textCanaries: [TextCanarySpec]
    public var textCanaryMinCosine: Double
    public var textTokens: Int64
    public init(canaryEmbedding: [Double] = [], canaryMinCosine: Double, imageEdge: Int64, imageTokens: Int64, maxPatches: Int64, model: AnalysisModel, modelDirectory: String, patchSize: Int64, poolingKernel: Int64, textCanaries: [TextCanarySpec] = [], textCanaryMinCosine: Double, textTokens: Int64) {
        self.canaryEmbedding = canaryEmbedding
        self.canaryMinCosine = canaryMinCosine
        self.imageEdge = imageEdge
        self.imageTokens = imageTokens
        self.maxPatches = maxPatches
        self.model = model
        self.modelDirectory = modelDirectory
        self.patchSize = patchSize
        self.poolingKernel = poolingKernel
        self.textCanaries = textCanaries
        self.textCanaryMinCosine = textCanaryMinCosine
        self.textTokens = textTokens
    }
}

public struct InferenceStatus: Codable, Sendable {
    public var budgetBytes: Int64
    public var error: String?
    public var failedJob: String?
    public var modelKey: String
    public var state: String
    public init(budgetBytes: Int64, error: String? = nil, failedJob: String? = nil, modelKey: String, state: String) {
        self.budgetBytes = budgetBytes
        self.error = error
        self.failedJob = failedJob
        self.modelKey = modelKey
        self.state = state
    }
}

public enum InsightKind: String, Codable, CaseIterable, Sendable {
    case `text`
    case `place`
    case `scene`
    case `people`
}

public struct InsightOutcomeTextData: Codable, Sendable {
    public var text: String
    public init(text: String) {
        self.text = text
    }
    private enum CodingKeys: String, CodingKey { case text }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["text"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        text = try values.decode(String.self, forKey: .text)
    }
}

public struct InsightOutcomePlaceData: Codable, Sendable {
    public var place: PlaceName
    public init(place: PlaceName) {
        self.place = place
    }
    private enum CodingKeys: String, CodingKey { case place }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["place"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        place = try values.decode(PlaceName.self, forKey: .place)
    }
}

public struct InsightOutcomeSceneData: Codable, Sendable {
    public var labels: [SceneLabel]
    public var words: [String]
    public init(labels: [SceneLabel] = [], words: [String] = []) {
        self.labels = labels
        self.words = words
    }
    private enum CodingKeys: String, CodingKey { case labels, words }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["labels", "words"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        labels = try values.decode([SceneLabel].self, forKey: .labels)
        words = try values.decode([String].self, forKey: .words)
    }
}

public struct InsightOutcomePeopleData: Codable, Sendable {
    public var people: [AssetPerson]
    public init(people: [AssetPerson] = []) {
        self.people = people
    }
    private enum CodingKeys: String, CodingKey { case people }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["people"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        people = try values.decode([AssetPerson].self, forKey: .people)
    }
}

public struct InsightOutcomeFailedData: Codable, Sendable {
    public var kind: InsightKind
    public var reason: String
    public init(kind: InsightKind, reason: String) {
        self.kind = kind
        self.reason = reason
    }
    private enum CodingKeys: String, CodingKey { case kind, reason }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["kind", "reason"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        kind = try values.decode(InsightKind.self, forKey: .kind)
        reason = try values.decode(String.self, forKey: .reason)
    }
}

public enum InsightOutcome: Codable, Sendable {
    case `text`(InsightOutcomeTextData)
    case `place`(InsightOutcomePlaceData)
    case `scene`(InsightOutcomeSceneData)
    case `people`(InsightOutcomePeopleData)
    case `failed`(InsightOutcomeFailedData)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "text":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .text(try values.decode(InsightOutcomeTextData.self, forKey: .data))
        case "place":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .place(try values.decode(InsightOutcomePlaceData.self, forKey: .data))
        case "scene":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .scene(try values.decode(InsightOutcomeSceneData.self, forKey: .data))
        case "people":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .people(try values.decode(InsightOutcomePeopleData.self, forKey: .data))
        case "failed":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .failed(try values.decode(InsightOutcomeFailedData.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .text(data):
            try values.encode("text", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .place(data):
            try values.encode("place", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .scene(data):
            try values.encode("scene", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .people(data):
            try values.encode("people", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .failed(data):
            try values.encode("failed", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct InsightPage: Codable, Sendable {
    public var assets: [StoredAsset]
    public var next: Int64?
    public init(assets: [StoredAsset] = [], next: Int64? = nil) {
        self.assets = assets
        self.next = next
    }
}

public struct InsightProgress: Codable, Sendable {
    public var done: Int64
    public var failed: Int64
    public var pending: Int64
    public init(done: Int64, failed: Int64, pending: Int64) {
        self.done = done
        self.failed = failed
        self.pending = pending
    }
}

public struct InsightReceipt: Codable, Sendable {
    public var saved: Int64
    public var stale: Int64
    public init(saved: Int64, stale: Int64) {
        self.saved = saved
        self.stale = stale
    }
}

public struct InsightResult: Codable, Sendable {
    public var key: AssetKey
    public var outcome: InsightOutcome
    public var revision: String
    public init(key: AssetKey, outcome: InsightOutcome, revision: String) {
        self.key = key
        self.outcome = outcome
        self.revision = revision
    }
}

public struct Intent: Codable, Sendable {
    public var aliases: [Alias]
    public var dependencies: [Dependency]
    public var digest: String
    public var direction: Direction
    public var edges: [Edge]
    public var encodingVersion: Int64
    public var observedAdditionalParents: [AssetKey]
    public var orderedStepIds: [String]
    public var ownerId: String
    public var resources: [Resource]
    public var scope: String
    public var selections: [Selection]
    public var sharedReferenceLimitationsAcknowledged: Bool
    public var supersedes: [StepRef]
    public init(aliases: [Alias] = [], dependencies: [Dependency] = [], digest: String, direction: Direction, edges: [Edge] = [], encodingVersion: Int64, observedAdditionalParents: [AssetKey] = [], orderedStepIds: [String] = [], ownerId: String, resources: [Resource] = [], scope: String, selections: [Selection] = [], sharedReferenceLimitationsAcknowledged: Bool, supersedes: [StepRef] = []) {
        self.aliases = aliases
        self.dependencies = dependencies
        self.digest = digest
        self.direction = direction
        self.edges = edges
        self.encodingVersion = encodingVersion
        self.observedAdditionalParents = observedAdditionalParents
        self.orderedStepIds = orderedStepIds
        self.ownerId = ownerId
        self.resources = resources
        self.scope = scope
        self.selections = selections
        self.sharedReferenceLimitationsAcknowledged = sharedReferenceLimitationsAcknowledged
        self.supersedes = supersedes
    }
    private enum CodingKeys: String, CodingKey { case aliases, dependencies, digest, direction, edges, encodingVersion, observedAdditionalParents, orderedStepIds, ownerId, resources, scope, selections, sharedReferenceLimitationsAcknowledged, supersedes }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["aliases", "dependencies", "digest", "direction", "edges", "encodingVersion", "observedAdditionalParents", "orderedStepIds", "ownerId", "resources", "scope", "selections", "sharedReferenceLimitationsAcknowledged", "supersedes"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        aliases = try values.decode([Alias].self, forKey: .aliases)
        dependencies = try values.decode([Dependency].self, forKey: .dependencies)
        digest = try values.decode(String.self, forKey: .digest)
        direction = try values.decode(Direction.self, forKey: .direction)
        edges = try values.decode([Edge].self, forKey: .edges)
        encodingVersion = try values.decode(Int64.self, forKey: .encodingVersion)
        observedAdditionalParents = try values.decode([AssetKey].self, forKey: .observedAdditionalParents)
        orderedStepIds = try values.decode([String].self, forKey: .orderedStepIds)
        ownerId = try values.decode(String.self, forKey: .ownerId)
        resources = try values.decode([Resource].self, forKey: .resources)
        scope = try values.decode(String.self, forKey: .scope)
        selections = try values.decode([Selection].self, forKey: .selections)
        sharedReferenceLimitationsAcknowledged = try values.decode(Bool.self, forKey: .sharedReferenceLimitationsAcknowledged)
        supersedes = try values.decode([StepRef].self, forKey: .supersedes)
    }
}

public struct JournalEntry: Codable, Sendable {
    public var ordinal: Int64
    public var photosHandoff: Bool?
    public var record: HistoryRecord
    public var restore: MetadataRestoreAvailability?
    public var visibility: AppleVisibilitySummary?
    public init(ordinal: Int64, photosHandoff: Bool? = nil, record: HistoryRecord, restore: MetadataRestoreAvailability? = nil, visibility: AppleVisibilitySummary? = nil) {
        self.ordinal = ordinal
        self.photosHandoff = photosHandoff
        self.record = record
        self.restore = restore
        self.visibility = visibility
    }
}

public struct JournalPage: Codable, Sendable {
    public var after: Int64?
    public var family: HistoryFamily
    public var limit: Int64
    public init(after: Int64? = nil, family: HistoryFamily, limit: Int64) {
        self.after = after
        self.family = family
        self.limit = limit
    }
}

public struct JournalWindow: Codable, Sendable {
    public var next: Int64?
    public var rows: [JournalEntry]
    public init(next: Int64? = nil, rows: [JournalEntry] = []) {
        self.next = next
        self.rows = rows
    }
}

public struct LibraryCounts: Codable, Sendable {
    public var favorites: Int64
    public var live: Int64
    public var raw: Int64
    public var total: Int64
    public var videos: Int64
    public init(favorites: Int64, live: Int64, raw: Int64, total: Int64, videos: Int64) {
        self.favorites = favorites
        self.live = live
        self.raw = raw
        self.total = total
        self.videos = videos
    }
}

public struct LibraryInfo: Codable, Sendable {
    public var appleAccess: ScanAccess
    public var autoCopies: [CopyStatus]
    public var destinations: [GalleryDestination]
    public var hintProgress: HintProgress?
    public var pendingAppleCount: Int64
    public var scopes: [ScopeCount]
    public init(appleAccess: ScanAccess, autoCopies: [CopyStatus] = [], destinations: [GalleryDestination] = [], hintProgress: HintProgress? = nil, pendingAppleCount: Int64, scopes: [ScopeCount] = []) {
        self.appleAccess = appleAccess
        self.autoCopies = autoCopies
        self.destinations = destinations
        self.hintProgress = hintProgress
        self.pendingAppleCount = pendingAppleCount
        self.scopes = scopes
    }
}

public enum LibraryReadiness: String, Codable, CaseIterable, Sendable {
    case `notReady`
    case `ready`
}

public struct LibrarySnapshot: Codable, Sendable {
    public var provider: Provider
    public var scope: String
    public var assets: [StoredAsset]
    public var access: ScanAccess
    public var scannedAt: Date?
    public init(provider: Provider, scope: String, assets: [StoredAsset] = [], access: ScanAccess, scannedAt: Date? = nil) {
        self.provider = provider
        self.scope = scope
        self.assets = assets
        self.access = access
        self.scannedAt = scannedAt
    }
}

public struct LiveAdditionalParent: Codable, Sendable {
    public var hasStack: Bool?
    public var isOffline: Bool?
    public var isTrashed: Bool?
    public var key: AssetKey
    public var revision: String
    public var visibility: LiveObservedVisibility?
    public init(hasStack: Bool? = nil, isOffline: Bool? = false, isTrashed: Bool? = nil, key: AssetKey, revision: String, visibility: LiveObservedVisibility? = nil) {
        self.hasStack = hasStack
        self.isOffline = isOffline
        self.isTrashed = isTrashed
        self.key = key
        self.revision = revision
        self.visibility = visibility
    }
}

public enum LiveDiscoveryTermination: String, Codable, CaseIterable, Sendable {
    case `exhaustedPages`
    case `pageBudget`
    case `unavailable`
}

public struct LiveKeepPrompt: Codable, Sendable {
    public var aliases: [LivePlacementPromptAlias]
    public var batchID: String
    public var closureID: String
    public var explanation: String
    public var generation: Int64
    public var grantID: String
    public var resources: [LivePlacementPromptResource]
    public var sceneID: String
    public var targets: [LiveKeepTarget]
    public init(aliases: [LivePlacementPromptAlias] = [], batchID: String, closureID: String, explanation: String, generation: Int64, grantID: String, resources: [LivePlacementPromptResource] = [], sceneID: String, targets: [LiveKeepTarget] = []) {
        self.aliases = aliases
        self.batchID = batchID
        self.closureID = closureID
        self.explanation = explanation
        self.generation = generation
        self.grantID = grantID
        self.resources = resources
        self.sceneID = sceneID
        self.targets = targets
    }
}

public struct LiveKeepTarget: Codable, Sendable {
    public var key: AssetKey
    public var name: String
    public var stepID: String
    public init(key: AssetKey, name: String, stepID: String) {
        self.key = key
        self.name = name
        self.stepID = stepID
    }
}

public enum LiveObservedVisibility: String, Codable, CaseIterable, Sendable {
    case `timeline`
    case `archive`
    case `hidden`
    case `locked`
}

public struct LiveParentObservation: Codable, Sendable {
    public var graphComplete: Bool
    public var malformedCandidates: Int64
    public var observations: Int64
    public var pagesObserved: Int64
    public var parents: [LiveAdditionalParent]
    public var protectedCandidates: Int64
    public var termination: LiveDiscoveryTermination
    public init(graphComplete: Bool, malformedCandidates: Int64, observations: Int64, pagesObserved: Int64, parents: [LiveAdditionalParent] = [], protectedCandidates: Int64, termination: LiveDiscoveryTermination) {
        self.graphComplete = graphComplete
        self.malformedCandidates = malformedCandidates
        self.observations = observations
        self.pagesObserved = pagesObserved
        self.parents = parents
        self.protectedCandidates = protectedCandidates
        self.termination = termination
    }
}

public struct LivePlacementCleanup: Codable, Sendable {
    public var canRetry: Bool
    public var captureID: String
    public var status: String
    public init(canRetry: Bool, captureID: String, status: String) {
        self.canRetry = canRetry
        self.captureID = captureID
        self.status = status
    }
}

public enum LivePlacementDestination: String, Codable, CaseIterable, Sendable {
    case `locked`
    case `timeline`
    case `archive`
}

public struct LivePlacementHistory: Codable, Sendable {
    public var batches: [LivePlacementHistoryBatch]
    public var historyNext: Int64?
    public var historyOlder: Bool
    public init(batches: [LivePlacementHistoryBatch] = [], historyNext: Int64? = nil, historyOlder: Bool) {
        self.batches = batches
        self.historyNext = historyNext
        self.historyOlder = historyOlder
    }
}

public struct LivePlacementHistoryBatch: Codable, Sendable {
    public var batchID: String
    public var canInspect: Bool
    public var canNewIntent: Bool
    public var parentKeys: [AssetKey]
    public var resources: [LivePlacementHistoryResource]
    public var retired: Bool
    public var supersedesStepIDs: [String]
    public init(batchID: String, canInspect: Bool, canNewIntent: Bool, parentKeys: [AssetKey] = [], resources: [LivePlacementHistoryResource] = [], retired: Bool, supersedesStepIDs: [String] = []) {
        self.batchID = batchID
        self.canInspect = canInspect
        self.canNewIntent = canNewIntent
        self.parentKeys = parentKeys
        self.resources = resources
        self.retired = retired
        self.supersedesStepIDs = supersedesStepIDs
    }
}

public struct LivePlacementHistoryResource: Codable, Sendable {
    public var allowedDestinations: [Placement]
    public var canKeep: Bool
    public var currentObservation: String
    public var historicalOutcome: String
    public var key: AssetKey
    public var name: String
    public var proposedDestination: Placement
    public var stepID: String?
    public init(allowedDestinations: [Placement] = [], canKeep: Bool, currentObservation: String, historicalOutcome: String, key: AssetKey, name: String, proposedDestination: Placement, stepID: String? = nil) {
        self.allowedDestinations = allowedDestinations
        self.canKeep = canKeep
        self.currentObservation = currentObservation
        self.historicalOutcome = historicalOutcome
        self.key = key
        self.name = name
        self.proposedDestination = proposedDestination
        self.stepID = stepID
    }
}

public struct LivePlacementPrompt: Codable, Sendable {
    public var aliases: [LivePlacementPromptAlias]
    public var batchID: String
    public var continuingAccessDisclosure: String
    public var generation: Int64
    public var grantID: String
    public var intentDigest: String
    public var resources: [LivePlacementPromptResource]
    public var sceneID: String
    public var sharedReferenceLimitationsAcknowledged: Bool
    public init(aliases: [LivePlacementPromptAlias] = [], batchID: String, continuingAccessDisclosure: String, generation: Int64, grantID: String, intentDigest: String, resources: [LivePlacementPromptResource] = [], sceneID: String, sharedReferenceLimitationsAcknowledged: Bool) {
        self.aliases = aliases
        self.batchID = batchID
        self.continuingAccessDisclosure = continuingAccessDisclosure
        self.generation = generation
        self.grantID = grantID
        self.intentDigest = intentDigest
        self.resources = resources
        self.sceneID = sceneID
        self.sharedReferenceLimitationsAcknowledged = sharedReferenceLimitationsAcknowledged
    }
}

public struct LivePlacementPromptAlias: Codable, Sendable {
    public var motionKey: AssetKey
    public var parentKey: AssetKey
    public init(motionKey: AssetKey, parentKey: AssetKey) {
        self.motionKey = motionKey
        self.parentKey = parentKey
    }
}

public struct LivePlacementPromptResource: Codable, Sendable {
    public var albumCount: Int64
    public var from: Placement
    public var key: AssetKey
    public var name: String
    public var removesAllAlbumMembership: Bool
    public var role: Role
    public var to: Placement
    public var unchanged: Bool
    public init(albumCount: Int64, from: Placement, key: AssetKey, name: String, removesAllAlbumMembership: Bool, role: Role, to: Placement, unchanged: Bool) {
        self.albumCount = albumCount
        self.from = from
        self.key = key
        self.name = name
        self.removesAllAlbumMembership = removesAllAlbumMembership
        self.role = role
        self.to = to
        self.unchanged = unchanged
    }
}

public struct LiveResourceDestination: Codable, Sendable {
    public var destination: Placement
    public var key: AssetKey
    public init(destination: Placement, key: AssetKey) {
        self.destination = destination
        self.key = key
    }
}

public struct LiveResourceReadFact: Codable, Sendable {
    public var checksum: String
    public var key: AssetKey
    public var revision: String
    public var role: LiveResourceRole
    public var visibility: LiveObservedVisibility
    public init(checksum: String, key: AssetKey, revision: String, role: LiveResourceRole, visibility: LiveObservedVisibility) {
        self.checksum = checksum
        self.key = key
        self.revision = revision
        self.role = role
        self.visibility = visibility
    }
}

public enum LiveResourceRole: String, Codable, CaseIterable, Sendable {
    case `parent`
    case `motion`
}

public struct LockedMediaInspectionVideoData: Codable, Sendable {
    public var pending: ImmichLockedVideoPending
    public init(pending: ImmichLockedVideoPending) {
        self.pending = pending
    }
    private enum CodingKeys: String, CodingKey { case pending }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["pending"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        pending = try values.decode(ImmichLockedVideoPending.self, forKey: .pending)
    }
}

public struct LockedMediaInspectionLiveData: Codable, Sendable {
    public var pending: ImmichLockedLivePending
    public var quoteDeadlineUnixMilliseconds: Int64
    public var remainingMilliseconds: Int64
    public init(pending: ImmichLockedLivePending, quoteDeadlineUnixMilliseconds: Int64, remainingMilliseconds: Int64) {
        self.pending = pending
        self.quoteDeadlineUnixMilliseconds = quoteDeadlineUnixMilliseconds
        self.remainingMilliseconds = remainingMilliseconds
    }
    private enum CodingKeys: String, CodingKey { case pending, quoteDeadlineUnixMilliseconds, remainingMilliseconds }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["pending", "quoteDeadlineUnixMilliseconds", "remainingMilliseconds"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        pending = try values.decode(ImmichLockedLivePending.self, forKey: .pending)
        quoteDeadlineUnixMilliseconds = try values.decode(Int64.self, forKey: .quoteDeadlineUnixMilliseconds)
        remainingMilliseconds = try values.decode(Int64.self, forKey: .remainingMilliseconds)
    }
}

public enum LockedMediaInspection: Codable, Sendable {
    case `video`(LockedMediaInspectionVideoData)
    case `live`(LockedMediaInspectionLiveData)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "video":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .video(try values.decode(LockedMediaInspectionVideoData.self, forKey: .data))
        case "live":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .live(try values.decode(LockedMediaInspectionLiveData.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .video(data):
            try values.encode("video", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .live(data):
            try values.encode("live", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public enum LockedMediaKind: String, Codable, CaseIterable, Sendable {
    case `video`
    case `live`
}

public enum LockedMediaPending: Codable, Sendable {
    case `video`(ImmichLockedVideoPending)
    case `live`(ImmichLockedLivePending)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "video":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .video(try values.decode(ImmichLockedVideoPending.self, forKey: .data))
        case "live":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .live(try values.decode(ImmichLockedLivePending.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .video(data):
            try values.encode("video", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .live(data):
            try values.encode("live", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct LockedMediaQuiescenceVideoData: Codable, Sendable {
    public var pending: ImmichLockedVideoPending?
    public init(pending: ImmichLockedVideoPending? = nil) {
        self.pending = pending
    }
    private enum CodingKeys: String, CodingKey { case pending }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["pending"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        pending = try values.decodeIfPresent(ImmichLockedVideoPending.self, forKey: .pending)
    }
}

public struct LockedMediaQuiescenceLiveData: Codable, Sendable {
    public var pending: ImmichLockedLivePending?
    public init(pending: ImmichLockedLivePending? = nil) {
        self.pending = pending
    }
    private enum CodingKeys: String, CodingKey { case pending }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["pending"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        pending = try values.decodeIfPresent(ImmichLockedLivePending.self, forKey: .pending)
    }
}

public enum LockedMediaQuiescence: Codable, Sendable {
    case `video`(LockedMediaQuiescenceVideoData)
    case `live`(LockedMediaQuiescenceLiveData)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "video":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .video(try values.decode(LockedMediaQuiescenceVideoData.self, forKey: .data))
        case "live":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .live(try values.decode(LockedMediaQuiescenceLiveData.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .video(data):
            try values.encode("video", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .live(data):
            try values.encode("live", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public enum LockedMediaTicket: Codable, Sendable {
    case `video`(ImmichLockedVideoTicket)
    case `live`(ImmichLockedLiveTicket)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "video":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .video(try values.decode(ImmichLockedVideoTicket.self, forKey: .data))
        case "live":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .live(try values.decode(ImmichLockedLiveTicket.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .video(data):
            try values.encode("video", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .live(data):
            try values.encode("live", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct LockedPage: Codable, Sendable {
    public var entries: [ImmichLockedEntry]
    public var next: Int64?
    public init(entries: [ImmichLockedEntry] = [], next: Int64? = nil) {
        self.entries = entries
        self.next = next
    }
}

public enum Media: String, Codable, CaseIterable, Sendable {
    case `image`
    case `video`
}

public enum MediaKind: String, Codable, CaseIterable, Sendable {
    case `photos`
    case `videos`
    case `live`
    case `raw`
    case `screenshots`
    case `panoramas`
    case `portraits`
    case `hdr`
    case `animated`
    case `spatial`
    case `slowMotion`
    case `timeLapse`
    case `screenRecordings`
    case `cinematic`
    case `selfies`
    case `bursts`
    case `longExposure`
    case `looping`
}

public struct MediaKindCount: Codable, Sendable {
    public var count: Int64
    public var kind: MediaKind
    public init(count: Int64, kind: MediaKind) {
        self.count = count
        self.kind = kind
    }
}

public struct MediaKindReply: Codable, Sendable {
    public var kinds: [MediaKindCount]
    public var seq: Int64
    public init(kinds: [MediaKindCount] = [], seq: Int64) {
        self.kinds = kinds
        self.seq = seq
    }
}

public struct MediaKindTally: Codable, Sendable {
    public var spec: BrowserOptions
    public init(spec: BrowserOptions) {
        self.spec = spec
    }
}

public struct MemberObservation: Codable, Sendable {
    public var key: AssetKey
    public var state: ObservedState
    public init(key: AssetKey, state: ObservedState) {
        self.key = key
        self.state = state
    }
    private enum CodingKeys: String, CodingKey { case key, state }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["key", "state"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        key = try values.decode(AssetKey.self, forKey: .key)
        state = try values.decode(ObservedState.self, forKey: .state)
    }
}

public enum MetadataAction: String, Codable, CaseIterable, Sendable {
    case `setCapturedAt`
    case `setLocation`
    case `removeLocation`
    case `setRating`
    case `editKeywords`
    case `setCaption`
}

public struct MetadataChange: Codable, Sendable {
    public var action: MetadataAction
    public var addedKeywords: [String]
    public var caption: String?
    public var capturedAt: Date?
    public var location: Coordinates?
    public var rating: Int64?
    public var removedKeywords: [String]
    public var timeZone: String?
    public init(action: MetadataAction, addedKeywords: [String] = [], caption: String? = nil, capturedAt: Date? = nil, location: Coordinates? = nil, rating: Int64? = nil, removedKeywords: [String] = [], timeZone: String? = nil) {
        self.action = action
        self.addedKeywords = addedKeywords
        self.caption = caption
        self.capturedAt = capturedAt
        self.location = location
        self.rating = rating
        self.removedKeywords = removedKeywords
        self.timeZone = timeZone
    }
}

public struct MetadataEditCapturedAtData: Codable, Sendable {
    public var local: String
    public var occurrence: Occurrence?
    public var zone: String
    public init(local: String, occurrence: Occurrence? = nil, zone: String) {
        self.local = local
        self.occurrence = occurrence
        self.zone = zone
    }
    private enum CodingKeys: String, CodingKey { case local, occurrence, zone }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["local", "occurrence", "zone"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        local = try values.decode(String.self, forKey: .local)
        occurrence = try values.decodeIfPresent(Occurrence.self, forKey: .occurrence)
        zone = try values.decode(String.self, forKey: .zone)
    }
}

public struct MetadataEditLocationData: Codable, Sendable {
    public var latitude: String
    public var longitude: String
    public init(latitude: String, longitude: String) {
        self.latitude = latitude
        self.longitude = longitude
    }
    private enum CodingKeys: String, CodingKey { case latitude, longitude }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["latitude", "longitude"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        latitude = try values.decode(String.self, forKey: .latitude)
        longitude = try values.decode(String.self, forKey: .longitude)
    }
}

public struct MetadataEditDescriptionData: Codable, Sendable {
    public var text: String
    public init(text: String) {
        self.text = text
    }
    private enum CodingKeys: String, CodingKey { case text }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["text"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        text = try values.decode(String.self, forKey: .text)
    }
}

public struct MetadataEditCaptionData: Codable, Sendable {
    public var text: String
    public init(text: String) {
        self.text = text
    }
    private enum CodingKeys: String, CodingKey { case text }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["text"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        text = try values.decode(String.self, forKey: .text)
    }
}

public struct MetadataEditRatingData: Codable, Sendable {
    public var stars: Int64
    public init(stars: Int64) {
        self.stars = stars
    }
    private enum CodingKeys: String, CodingKey { case stars }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["stars"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        stars = try values.decode(Int64.self, forKey: .stars)
    }
}

public struct MetadataEditKeywordsData: Codable, Sendable {
    public var add: [String]
    public var remove: [String]
    public init(add: [String] = [], remove: [String] = []) {
        self.add = add
        self.remove = remove
    }
    private enum CodingKeys: String, CodingKey { case add, remove }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["add", "remove"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        add = try values.decode([String].self, forKey: .add)
        remove = try values.decode([String].self, forKey: .remove)
    }
}

public enum MetadataEdit: Codable, Sendable {
    case `capturedAt`(MetadataEditCapturedAtData)
    case `location`(MetadataEditLocationData)
    case `removeLocation`
    case `description`(MetadataEditDescriptionData)
    case `caption`(MetadataEditCaptionData)
    case `rating`(MetadataEditRatingData)
    case `keywords`(MetadataEditKeywordsData)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "capturedAt":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .capturedAt(try values.decode(MetadataEditCapturedAtData.self, forKey: .data))
        case "location":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .location(try values.decode(MetadataEditLocationData.self, forKey: .data))
        case "removeLocation":
            try requireSchemaKeys(decoder, allowed: ["type"])
            self = .removeLocation
        case "description":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .description(try values.decode(MetadataEditDescriptionData.self, forKey: .data))
        case "caption":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .caption(try values.decode(MetadataEditCaptionData.self, forKey: .data))
        case "rating":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .rating(try values.decode(MetadataEditRatingData.self, forKey: .data))
        case "keywords":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .keywords(try values.decode(MetadataEditKeywordsData.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .capturedAt(data):
            try values.encode("capturedAt", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .location(data):
            try values.encode("location", forKey: .type)
            try values.encode(data, forKey: .data)
        case .removeLocation:
            try values.encode("removeLocation", forKey: .type)
        case let .description(data):
            try values.encode("description", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .caption(data):
            try values.encode("caption", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .rating(data):
            try values.encode("rating", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .keywords(data):
            try values.encode("keywords", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct MetadataObservation: Codable, Sendable {
    public var key: AssetKey
    public var unavailable: Bool
    public var witness: MetadataWitness?
    public init(key: AssetKey, unavailable: Bool, witness: MetadataWitness? = nil) {
        self.key = key
        self.unavailable = unavailable
        self.witness = witness
    }
}

public enum MetadataOutcome: String, Codable, CaseIterable, Sendable {
    case `submittedUnknown`
    case `notApplied`
    case `verifiedApplied`
}

public struct MetadataRecord: Codable, Sendable {
    public var after: [MetadataWitness]
    public var before: [MetadataWitness]
    public var current: [MetadataObservation]
    public var edit: MetadataEdit
    public var id: String
    public var keys: [AssetKey]
    public var memberEdits: [MetadataEdit]
    public var outcome: MetadataOutcome
    public var restores: String?
    public init(after: [MetadataWitness] = [], before: [MetadataWitness] = [], current: [MetadataObservation] = [], edit: MetadataEdit, id: String, keys: [AssetKey] = [], memberEdits: [MetadataEdit] = [], outcome: MetadataOutcome, restores: String? = nil) {
        self.after = after
        self.before = before
        self.current = current
        self.edit = edit
        self.id = id
        self.keys = keys
        self.memberEdits = memberEdits
        self.outcome = outcome
        self.restores = restores
    }
}

public struct MetadataRestoreAvailability: Codable, Sendable {
    public var id: String
    public var originalReason: String?
    public var undoReason: String?
    public init(id: String, originalReason: String? = nil, undoReason: String? = nil) {
        self.id = id
        self.originalReason = originalReason
        self.undoReason = undoReason
    }
}

public struct MetadataTarget: Codable, Sendable {
    public var canRemoveLocation: Bool
    public var capturedAt: Date?
    public var datesVary: Bool
    public var disabledReason: String?
    public var id: String
    public var keys: [AssetKey]
    public var location: Coordinates?
    public var locationsVary: Bool
    public var provider: Provider
    public init(canRemoveLocation: Bool, capturedAt: Date? = nil, datesVary: Bool, disabledReason: String? = nil, id: String, keys: [AssetKey] = [], location: Coordinates? = nil, locationsVary: Bool, provider: Provider) {
        self.canRemoveLocation = canRemoveLocation
        self.capturedAt = capturedAt
        self.datesVary = datesVary
        self.disabledReason = disabledReason
        self.id = id
        self.keys = keys
        self.location = location
        self.locationsVary = locationsVary
        self.provider = provider
    }
}

public struct MetadataValues: Codable, Sendable {
    public var caption: String?
    public var capturedAt: Date?
    public var description: String
    public var keywords: [String]?
    public var latitude: Double?
    public var longitude: Double?
    public var rating: Int64?
    public var timeZone: String?
    public init(caption: String? = nil, capturedAt: Date? = nil, description: String, keywords: [String]? = nil, latitude: Double? = nil, longitude: Double? = nil, rating: Int64? = nil, timeZone: String? = nil) {
        self.caption = caption
        self.capturedAt = capturedAt
        self.description = description
        self.keywords = keywords
        self.latitude = latitude
        self.longitude = longitude
        self.rating = rating
        self.timeZone = timeZone
    }
}

public struct MetadataWitness: Codable, Sendable {
    public var asset: StoredAsset
    public var values: MetadataValues
    public init(asset: StoredAsset, values: MetadataValues) {
        self.asset = asset
        self.values = values
    }
}

public struct NativeColorPlan: Codable, Sendable {
    public var brightness: Double
    public var contrast: Double
    public var exposureEv: Double
    public var filter: ImageColorFilter
    public var saturation: Double
    public init(brightness: Double, contrast: Double, exposureEv: Double, filter: ImageColorFilter, saturation: Double) {
        self.brightness = brightness
        self.contrast = contrast
        self.exposureEv = exposureEv
        self.filter = filter
        self.saturation = saturation
    }
}

public struct NoSubmissionRecord: Codable, Sendable {
    public var attemptId: String
    public var batchId: String
    public var intentDigest: String
    public var key: AssetKey
    public var stepId: String
    public init(attemptId: String, batchId: String, intentDigest: String, key: AssetKey, stepId: String) {
        self.attemptId = attemptId
        self.batchId = batchId
        self.intentDigest = intentDigest
        self.key = key
        self.stepId = stepId
    }
    private enum CodingKeys: String, CodingKey { case attemptId, batchId, intentDigest, key, stepId }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["attemptId", "batchId", "intentDigest", "key", "stepId"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        attemptId = try values.decode(String.self, forKey: .attemptId)
        batchId = try values.decode(String.self, forKey: .batchId)
        intentDigest = try values.decode(String.self, forKey: .intentDigest)
        key = try values.decode(AssetKey.self, forKey: .key)
        stepId = try values.decode(String.self, forKey: .stepId)
    }
}

public enum ObservationFailure: String, Codable, CaseIterable, Sendable {
    case `denied`
    case `unavailable`
    case `identityMismatch`
    case `unsupported`
    case `malformed`
}

public enum ObservedState: Codable, Sendable {
    case `notObserved`
    case `own`(Fact)
    case `unavailable`(ObservationFailure)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "notObserved":
            try requireSchemaKeys(decoder, allowed: ["type"])
            self = .notObserved
        case "own":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .own(try values.decode(Fact.self, forKey: .data))
        case "unavailable":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .unavailable(try values.decode(ObservationFailure.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .notObserved:
            try values.encode("notObserved", forKey: .type)
        case let .own(data):
            try values.encode("own", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .unavailable(data):
            try values.encode("unavailable", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public enum Occurrence: String, Codable, CaseIterable, Sendable {
    case `earlier`
    case `later`
}

public struct OrdinaryContentAuthorization: Codable, Sendable {
    public var expectedRevision: String
    public var purpose: OrdinaryContentPurpose
    public var sourceKeys: [AssetKey]
    public init(expectedRevision: String, purpose: OrdinaryContentPurpose, sourceKeys: [AssetKey] = []) {
        self.expectedRevision = expectedRevision
        self.purpose = purpose
        self.sourceKeys = sourceKeys
    }
}

public enum OrdinaryContentPurpose: String, Codable, CaseIterable, Sendable {
    case `read`
    case `destinationReadback`
    case `visibilityReconciliation`
    case `selectedPresentationMetadata`
}

public struct OrdinaryLivePairAction: Codable, Sendable {
    public var canPlay: Bool
    public var canRefresh: Bool
    public var cleanupRequestID: String?
    public var parentKey: AssetKey
    public init(canPlay: Bool, canRefresh: Bool, cleanupRequestID: String? = nil, parentKey: AssetKey) {
        self.canPlay = canPlay
        self.canRefresh = canRefresh
        self.cleanupRequestID = cleanupRequestID
        self.parentKey = parentKey
    }
}

public struct OrdinaryLiveReadProgress: Codable, Sendable {
    public var canCancel: Bool
    public var phase: String
    public var requestID: String
    public init(canCancel: Bool, phase: String, requestID: String) {
        self.canCancel = canCancel
        self.phase = phase
        self.requestID = requestID
    }
}

public struct OrdinarySelectedImageAccess: Codable, Sendable {
    public var generation: Int64
    public var key: AssetKey
    public var kind: OrdinarySelectedImageKind
    public var proofID: String
    public var requestID: String
    public var sceneID: String
    public var stagedID: String
    public init(generation: Int64, key: AssetKey, kind: OrdinarySelectedImageKind, proofID: String, requestID: String, sceneID: String, stagedID: String) {
        self.generation = generation
        self.key = key
        self.kind = kind
        self.proofID = proofID
        self.requestID = requestID
        self.sceneID = sceneID
        self.stagedID = stagedID
    }
}

public struct OrdinarySelectedImageAuthority: Codable, Sendable {
    public var kind: OrdinarySelectedImageKind
    public var proofID: String
    public var request: HttpRequest
    public init(kind: OrdinarySelectedImageKind, proofID: String, request: HttpRequest) {
        self.kind = kind
        self.proofID = proofID
        self.request = request
    }
    private enum CodingKeys: String, CodingKey { case kind, proofID, request }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["kind", "proofID", "request"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        kind = try values.decode(OrdinarySelectedImageKind.self, forKey: .kind)
        proofID = try values.decode(String.self, forKey: .proofID)
        request = try values.decode(HttpRequest.self, forKey: .request)
    }
}

public enum OrdinarySelectedImageKind: String, Codable, CaseIterable, Sendable {
    case `thumbnail`
    case `preview`
}

public struct OrdinarySelectedImageRequest: Codable, Sendable {
    public var generation: Int64
    public var key: AssetKey
    public var kind: OrdinarySelectedImageKind
    public var proofID: String
    public var requestID: String
    public var sceneID: String
    public init(generation: Int64, key: AssetKey, kind: OrdinarySelectedImageKind, proofID: String, requestID: String, sceneID: String) {
        self.generation = generation
        self.key = key
        self.kind = kind
        self.proofID = proofID
        self.requestID = requestID
        self.sceneID = sceneID
    }
}

public struct OrdinarySelectedPresentation: Codable, Sendable {
    public var currentVisibility: OrdinarySelectedVisibility
    public var generation: Int64
    public var key: AssetKey
    public var proofID: String
    public init(currentVisibility: OrdinarySelectedVisibility, generation: Int64, key: AssetKey, proofID: String) {
        self.currentVisibility = currentVisibility
        self.generation = generation
        self.key = key
        self.proofID = proofID
    }
}

public enum OrdinarySelectedVisibility: String, Codable, CaseIterable, Sendable {
    case `timeline`
    case `archive`
}

public struct OrganizationDate: Codable, Sendable {
    public var day: Int64
    public var month: Int64
    public var timeZone: String
    public var year: Int64
    public init(day: Int64, month: Int64, timeZone: String, year: Int64) {
        self.day = day
        self.month = month
        self.timeZone = timeZone
        self.year = year
    }
}

public struct OrganizationDuplicates: Codable, Sendable {
    public var after: String?
    public var limit: Int64
    public init(after: String? = nil, limit: Int64) {
        self.after = after
        self.limit = limit
    }
}

public struct OrganizationMember: Codable, Sendable {
    public var key: AssetKey
    public var name: String
    public var revision: String
    public init(key: AssetKey, name: String, revision: String) {
        self.key = key
        self.name = name
        self.revision = revision
    }
}

public struct OrganizationPeopleView: Codable, Sendable {
    public var error: String?
    public var groups: [OrganizationPersonGroup]
    public var loaded: Bool
    public var loading: Bool
    public var partialCoverage: Bool
    public var truncated: Bool
    public init(error: String? = nil, groups: [OrganizationPersonGroup] = [], loaded: Bool, loading: Bool, partialCoverage: Bool, truncated: Bool) {
        self.error = error
        self.groups = groups
        self.loaded = loaded
        self.loading = loading
        self.partialCoverage = partialCoverage
        self.truncated = truncated
    }
}

public struct OrganizationPersonGroup: Codable, Sendable {
    public var id: String
    public var members: [OrganizationMember]
    public var name: String
    public var personID: String
    public var scope: String
    public init(id: String, members: [OrganizationMember] = [], name: String, personID: String, scope: String) {
        self.id = id
        self.members = members
        self.name = name
        self.personID = personID
        self.scope = scope
    }
}

public struct OrganizationPlaces: Codable, Sendable {
    public var after: Int64?
    public var limit: Int64
    public init(after: Int64? = nil, limit: Int64) {
        self.after = after
        self.limit = limit
    }
}

public struct OrganizationRecollections: Codable, Sendable {
    public var reference: OrganizationDate
    public init(reference: OrganizationDate) {
        self.reference = reference
    }
}

public struct OrganizationRecords: Codable, Sendable {
    public var after: Int64?
    public var group: RecordGroup
    public var limit: Int64
    public init(after: Int64? = nil, group: RecordGroup, limit: Int64) {
        self.after = after
        self.group = group
        self.limit = limit
    }
}

public enum OriginalMatchFilter: String, Codable, CaseIterable, Sendable {
    case `matchingCopies`
    case `noMatch`
    case `needsReview`
}

public struct OutcomeUnknownData: Codable, Sendable {
    public var accepted: Accepted204?
    public var attempt_id: String
    public init(accepted: Accepted204? = nil, attempt_id: String) {
        self.accepted = accepted
        self.attempt_id = attempt_id
    }
    private enum CodingKeys: String, CodingKey { case accepted, attempt_id }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["accepted", "attempt_id"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        accepted = try values.decodeIfPresent(Accepted204.self, forKey: .accepted)
        attempt_id = try values.decode(String.self, forKey: .attempt_id)
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        try values.encode(accepted, forKey: .accepted)
        try values.encode(attempt_id, forKey: .attempt_id)
    }
}

public struct OutcomeAppliedData: Codable, Sendable {
    public var accepted: Accepted204
    public var attempt_id: String
    public var verified_post: PostFacts
    public init(accepted: Accepted204, attempt_id: String, verified_post: PostFacts) {
        self.accepted = accepted
        self.attempt_id = attempt_id
        self.verified_post = verified_post
    }
    private enum CodingKeys: String, CodingKey { case accepted, attempt_id, verified_post }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["accepted", "attempt_id", "verified_post"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        accepted = try values.decode(Accepted204.self, forKey: .accepted)
        attempt_id = try values.decode(String.self, forKey: .attempt_id)
        verified_post = try values.decode(PostFacts.self, forKey: .verified_post)
    }
}

public struct OutcomeNotAppliedData: Codable, Sendable {
    public var attempt_id: String
    public var no_submission: NoSubmissionRecord
    public init(attempt_id: String, no_submission: NoSubmissionRecord) {
        self.attempt_id = attempt_id
        self.no_submission = no_submission
    }
    private enum CodingKeys: String, CodingKey { case attempt_id, no_submission }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["attempt_id", "no_submission"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        attempt_id = try values.decode(String.self, forKey: .attempt_id)
        no_submission = try values.decode(NoSubmissionRecord.self, forKey: .no_submission)
    }
}

public enum Outcome: Codable, Sendable {
    case `notStarted`
    case `unknown`(OutcomeUnknownData)
    case `applied`(OutcomeAppliedData)
    case `notApplied`(OutcomeNotAppliedData)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "notStarted":
            try requireSchemaKeys(decoder, allowed: ["type"])
            self = .notStarted
        case "unknown":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .unknown(try values.decode(OutcomeUnknownData.self, forKey: .data))
        case "applied":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .applied(try values.decode(OutcomeAppliedData.self, forKey: .data))
        case "notApplied":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .notApplied(try values.decode(OutcomeNotAppliedData.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .notStarted:
            try values.encode("notStarted", forKey: .type)
        case let .unknown(data):
            try values.encode("unknown", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .applied(data):
            try values.encode("applied", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .notApplied(data):
            try values.encode("notApplied", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct PairImageAccess: Codable, Sendable {
    public var kind: OrdinarySelectedImageKind
    public var ownerID: String
    public var presentation: PairPresentation
    public var requestID: String
    public var sceneID: String
    public var stagedID: String
    public init(kind: OrdinarySelectedImageKind, ownerID: String, presentation: PairPresentation, requestID: String, sceneID: String, stagedID: String) {
        self.kind = kind
        self.ownerID = ownerID
        self.presentation = presentation
        self.requestID = requestID
        self.sceneID = sceneID
        self.stagedID = stagedID
    }
}

public struct PairImagePending: Codable, Sendable {
    public var kind: OrdinarySelectedImageKind
    public var ownerID: String
    public var presentation: PairPresentation
    public var requestID: String
    public var sceneID: String
    public init(kind: OrdinarySelectedImageKind, ownerID: String, presentation: PairPresentation, requestID: String, sceneID: String) {
        self.kind = kind
        self.ownerID = ownerID
        self.presentation = presentation
        self.requestID = requestID
        self.sceneID = sceneID
    }
}

public struct PairImageResult: Codable, Sendable {
    public var requestID: String
    public var stagedID: String
    public init(requestID: String, stagedID: String) {
        self.requestID = requestID
        self.stagedID = stagedID
    }
}

public struct PairImageTicket: Codable, Sendable {
    public var expectedRevision: String
    public var kind: OrdinarySelectedImageKind
    public var ownerID: String
    public var presentation: PairPresentation
    public var request: HttpRequest
    public var requestID: String
    public var sceneID: String
    public init(expectedRevision: String, kind: OrdinarySelectedImageKind, ownerID: String, presentation: PairPresentation, request: HttpRequest, requestID: String, sceneID: String) {
        self.expectedRevision = expectedRevision
        self.kind = kind
        self.ownerID = ownerID
        self.presentation = presentation
        self.request = request
        self.requestID = requestID
        self.sceneID = sceneID
    }
}

public struct PairPresentation: Codable, Sendable {
    public var generation: Int64
    public var motionKey: AssetKey
    public var motionVisibility: Placement
    public var parentKey: AssetKey
    public var parentVisibility: Placement
    public var proofID: String
    public init(generation: Int64, motionKey: AssetKey, motionVisibility: Placement, parentKey: AssetKey, parentVisibility: Placement, proofID: String) {
        self.generation = generation
        self.motionKey = motionKey
        self.motionVisibility = motionVisibility
        self.parentKey = parentKey
        self.parentVisibility = parentVisibility
        self.proofID = proofID
    }
}

public struct PasteEditsPrompt: Codable, Sendable {
    public var names: [String]
    public var options: EditCopyOptions
    public var sourceName: String
    public var unchangedCount: Int64
    public init(names: [String] = [], options: EditCopyOptions, sourceName: String, unchangedCount: Int64) {
        self.names = names
        self.options = options
        self.sourceName = sourceName
        self.unchangedCount = unchangedCount
    }
}

public struct PendingEditPaste: Codable, Sendable {
    public var before: TransferBundle
    public var initialAdjustment: AppleAdjustment?
    public var key: AssetKey
    public var name: String
    public var plan: ImageRenderPlan
    public init(before: TransferBundle, initialAdjustment: AppleAdjustment? = nil, key: AssetKey, name: String, plan: ImageRenderPlan) {
        self.before = before
        self.initialAdjustment = initialAdjustment
        self.key = key
        self.name = name
        self.plan = plan
    }
    private enum CodingKeys: String, CodingKey { case before, initialAdjustment, key, name, plan }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["before", "initialAdjustment", "key", "name", "plan"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        before = try values.decode(TransferBundle.self, forKey: .before)
        initialAdjustment = try values.decodeIfPresent(AppleAdjustment.self, forKey: .initialAdjustment)
        key = try values.decode(AssetKey.self, forKey: .key)
        name = try values.decode(String.self, forKey: .name)
        plan = try values.decode(ImageRenderPlan.self, forKey: .plan)
    }
}

public struct PendingUpload: Codable, Sendable {
    public var key: AssetKey
    public var liveId: String?
    public var phase: UploadPhase
    public var resource: PhotoResource
    public var signature: FileSignature
    public var source: StoredAsset
    public init(key: AssetKey, liveId: String? = nil, phase: UploadPhase, resource: PhotoResource, signature: FileSignature, source: StoredAsset) {
        self.key = key
        self.liveId = liveId
        self.phase = phase
        self.resource = resource
        self.signature = signature
        self.source = source
    }
    private enum CodingKeys: String, CodingKey { case key, liveId, phase, resource, signature, source }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["key", "liveId", "phase", "resource", "signature", "source"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        key = try values.decode(AssetKey.self, forKey: .key)
        liveId = try values.decodeIfPresent(String.self, forKey: .liveId)
        phase = try values.decode(UploadPhase.self, forKey: .phase)
        resource = try values.decode(PhotoResource.self, forKey: .resource)
        signature = try values.decode(FileSignature.self, forKey: .signature)
        source = try values.decode(StoredAsset.self, forKey: .source)
    }
}

public struct People: Codable, Sendable {
    public var after: PersonCursor?
    public var keys: [PersonKey]
    public var limit: Int64
    public init(after: PersonCursor? = nil, keys: [PersonKey] = [], limit: Int64) {
        self.after = after
        self.keys = keys
        self.limit = limit
    }
}

public struct PersonCursor: Codable, Sendable {
    public var count: Int64
    public var id: Int64
    public var isUnnamed: Bool
    public init(count: Int64, id: Int64, isUnnamed: Bool) {
        self.count = count
        self.id = id
        self.isUnnamed = isUnnamed
    }
}

public struct PersonKey: Codable, Sendable {
    public var id: String
    public var scope: String
    public init(id: String, scope: String) {
        self.id = id
        self.scope = scope
    }
}

public struct PersonSummary: Codable, Sendable {
    public var count: Int64
    public var cover: PreviewRef?
    public var cursor: PersonCursor
    public var key: PersonKey
    public var name: String
    public init(count: Int64, cover: PreviewRef? = nil, cursor: PersonCursor, key: PersonKey, name: String) {
        self.count = count
        self.cover = cover
        self.cursor = cursor
        self.key = key
        self.name = name
    }
}

public struct PhotoConditions: Codable, Sendable {
    public var edited: Bool?
    public var favorite: Bool?
    public var hideScreenshots: Bool?
    public var keywords: [String]
    public var kinds: [MediaKind]
    public var labels: [SceneLabel]
    public var minimumRating: Int64?
    public var people: [PersonKey]
    public var ratings: [Int64]
    public var withoutAlbum: Bool?
    public init(edited: Bool? = nil, favorite: Bool? = nil, hideScreenshots: Bool? = nil, keywords: [String] = [], kinds: [MediaKind] = [], labels: [SceneLabel] = [], minimumRating: Int64? = nil, people: [PersonKey] = [], ratings: [Int64] = [], withoutAlbum: Bool? = nil) {
        self.edited = edited
        self.favorite = favorite
        self.hideScreenshots = hideScreenshots
        self.keywords = keywords
        self.kinds = kinds
        self.labels = labels
        self.minimumRating = minimumRating
        self.people = people
        self.ratings = ratings
        self.withoutAlbum = withoutAlbum
    }
}

public struct PhotoCopy: Codable, Sendable {
    public var hasRecognizedText: Bool?
    public var key: AssetKey
    public var labels: [SceneLabel]?
    public var metadata: AssetMetadata?
    public var people: [AssetPerson]?
    public var place: PlaceName?
    public init(hasRecognizedText: Bool? = nil, key: AssetKey, labels: [SceneLabel]? = nil, metadata: AssetMetadata? = nil, people: [AssetPerson]? = nil, place: PlaceName? = nil) {
        self.hasRecognizedText = hasRecognizedText
        self.key = key
        self.labels = labels
        self.metadata = metadata
        self.people = people
        self.place = place
    }
}

public struct PhotoDescription: Codable, Sendable {
    public var appDescription: String?
    public var caption: String?
    public var draft: String?
    public var issue: DescriptionIssue?
    public var target: String
    public init(appDescription: String? = nil, caption: String? = nil, draft: String? = nil, issue: DescriptionIssue? = nil, target: String) {
        self.appDescription = appDescription
        self.caption = caption
        self.draft = draft
        self.issue = issue
        self.target = target
    }
}

public struct PhotoDetail: Codable, Sendable {
    public var id: Int64
    public init(id: Int64) {
        self.id = id
    }
}

public enum PhotoFilter: String, Codable, CaseIterable, Sendable {
    case `all`
    case `favorites`
    case `photos`
    case `videos`
    case `live`
    case `raw`
}

public struct PhotoInfo: Codable, Sendable {
    public var albums: [AlbumKey]
    public var appleHideKeys: [AssetKey]
    public var copies: [PhotoCopy]
    public var description: String
    public var descriptions: [PhotoDescription]
    public var editingTargets: [EditingTarget]
    public var height: Int64?
    public var id: Int64
    public var media: PlaybackKind?
    public var members: [StoredAsset]
    public var metadataTargets: [MetadataTarget]
    public var moveSources: [GalleryDestinationKey]
    public var operationKeys: [AssetKey]
    public var presence: Presence
    public var previewChoices: [PreviewChoice]
    public var rawGaps: [RawGap]
    public var width: Int64?
    public init(albums: [AlbumKey] = [], appleHideKeys: [AssetKey] = [], copies: [PhotoCopy] = [], description: String, descriptions: [PhotoDescription] = [], editingTargets: [EditingTarget] = [], height: Int64? = nil, id: Int64, media: PlaybackKind? = nil, members: [StoredAsset] = [], metadataTargets: [MetadataTarget] = [], moveSources: [GalleryDestinationKey] = [], operationKeys: [AssetKey] = [], presence: Presence, previewChoices: [PreviewChoice] = [], rawGaps: [RawGap] = [], width: Int64? = nil) {
        self.albums = albums
        self.appleHideKeys = appleHideKeys
        self.copies = copies
        self.description = description
        self.descriptions = descriptions
        self.editingTargets = editingTargets
        self.height = height
        self.id = id
        self.media = media
        self.members = members
        self.metadataTargets = metadataTargets
        self.moveSources = moveSources
        self.operationKeys = operationKeys
        self.presence = presence
        self.previewChoices = previewChoices
        self.rawGaps = rawGaps
        self.width = width
    }
}

public struct PhotoMap: Codable, Sendable {
    public var across: Int64
    public var latitude: Double
    public var latitudeSpan: Double
    public var longitude: Double
    public var longitudeSpan: Double
    public init(across: Int64, latitude: Double, latitudeSpan: Double, longitude: Double, longitudeSpan: Double) {
        self.across = across
        self.latitude = latitude
        self.latitudeSpan = latitudeSpan
        self.longitude = longitude
        self.longitudeSpan = longitudeSpan
    }
}

public struct PhotoPosition: Codable, Sendable {
    public var index: Int64
    public var section: Int64?
    public var seq: Int64
    public init(index: Int64, section: Int64? = nil, seq: Int64) {
        self.index = index
        self.section = section
        self.seq = seq
    }
}

public struct PhotoResource: Codable, Sendable {
    public var id: String
    public var name: String
    public var role: ResourceRole
    public var sha1: String?
    public var bytes: Int64?
    public init(id: String, name: String, role: ResourceRole, sha1: String? = nil, bytes: Int64? = nil) {
        self.id = id
        self.name = name
        self.role = role
        self.sha1 = sha1
        self.bytes = bytes
    }
}

public enum PhotoSort: String, Codable, CaseIterable, Sendable {
    case `newest`
    case `oldest`
    case `name`
    case `addedNewest`
    case `addedOldest`
}

public struct PhotoTile: Codable, Sendable {
    public var badges: Int64
    public var candidate: AssetKey?
    public var cursor: Cursor
    public var id: Int64
    public var memberCount: Int64
    public var playback: PlaybackKind?
    public var presence: Presence
    public var preview: PreviewRef
    public var selected: Bool
    public init(badges: Int64, candidate: AssetKey? = nil, cursor: Cursor, id: Int64, memberCount: Int64, playback: PlaybackKind? = nil, presence: Presence, preview: PreviewRef, selected: Bool) {
        self.badges = badges
        self.candidate = candidate
        self.cursor = cursor
        self.id = id
        self.memberCount = memberCount
        self.playback = playback
        self.presence = presence
        self.preview = preview
        self.selected = selected
    }
}

public struct PhotoTiles: Codable, Sendable {
    public var ids: [Int64]
    public var spec: BrowserOptions?
    public init(ids: [Int64] = [], spec: BrowserOptions? = nil) {
        self.ids = ids
        self.spec = spec
    }
}

public struct PixelCrop: Codable, Sendable {
    public var height: Int64
    public var width: Int64
    public var x: Int64
    public var y: Int64
    public init(height: Int64, width: Int64, x: Int64, y: Int64) {
        self.height = height
        self.width = width
        self.x = x
        self.y = y
    }
    private enum CodingKeys: String, CodingKey { case height, width, x, y }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["height", "width", "x", "y"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        height = try values.decode(Int64.self, forKey: .height)
        width = try values.decode(Int64.self, forKey: .width)
        x = try values.decode(Int64.self, forKey: .x)
        y = try values.decode(Int64.self, forKey: .y)
    }
}

public struct PixelSize: Codable, Sendable {
    public var height: Int64
    public var width: Int64
    public init(height: Int64, width: Int64) {
        self.height = height
        self.width = width
    }
    private enum CodingKeys: String, CodingKey { case height, width }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["height", "width"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        height = try values.decode(Int64.self, forKey: .height)
        width = try values.decode(Int64.self, forKey: .width)
    }
}

public struct PlaceName: Codable, Sendable {
    public var city: String?
    public var country: String?
    public var district: String?
    public var name: String?
    public var state: String?
    public init(city: String? = nil, country: String? = nil, district: String? = nil, name: String? = nil, state: String? = nil) {
        self.city = city
        self.country = country
        self.district = district
        self.name = name
        self.state = state
    }
    private enum CodingKeys: String, CodingKey { case city, country, district, name, state }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["city", "country", "district", "name", "state"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        city = try values.decodeIfPresent(String.self, forKey: .city)
        country = try values.decodeIfPresent(String.self, forKey: .country)
        district = try values.decodeIfPresent(String.self, forKey: .district)
        name = try values.decodeIfPresent(String.self, forKey: .name)
        state = try values.decodeIfPresent(String.self, forKey: .state)
    }
}

public enum Placement: String, Codable, CaseIterable, Sendable {
    case `timeline`
    case `archive`
    case `hidden`
    case `locked`
}

public enum PlaybackKind: String, Codable, CaseIterable, Sendable {
    case `video`
    case `live`
}

public struct PlaybackPlan: Codable, Sendable {
    public var files: [String]
    public var kind: PlaybackKind
    public var name: String
    public var sourceKeys: [AssetKey]
    public init(files: [String] = [], kind: PlaybackKind, name: String, sourceKeys: [AssetKey] = []) {
        self.files = files
        self.kind = kind
        self.name = name
        self.sourceKeys = sourceKeys
    }
}

public struct PositionOf: Codable, Sendable {
    public var anchors: [Cursor]
    public var cursor: Cursor
    public var grouping: Grouping
    public var spec: BrowserOptions
    public init(anchors: [Cursor] = [], cursor: Cursor, grouping: Grouping, spec: BrowserOptions) {
        self.anchors = anchors
        self.cursor = cursor
        self.grouping = grouping
        self.spec = spec
    }
}

public struct PostFacts: Codable, Sendable {
    public var attemptId: String
    public var batchId: String
    public var digest: String
    public var encodingVersion: Int64
    public var intentDigest: String
    public var resources: [ResourceObservation]
    public var stepId: String
    public init(attemptId: String, batchId: String, digest: String, encodingVersion: Int64, intentDigest: String, resources: [ResourceObservation] = [], stepId: String) {
        self.attemptId = attemptId
        self.batchId = batchId
        self.digest = digest
        self.encodingVersion = encodingVersion
        self.intentDigest = intentDigest
        self.resources = resources
        self.stepId = stepId
    }
    private enum CodingKeys: String, CodingKey { case attemptId, batchId, digest, encodingVersion, intentDigest, resources, stepId }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["attemptId", "batchId", "digest", "encodingVersion", "intentDigest", "resources", "stepId"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        attemptId = try values.decode(String.self, forKey: .attemptId)
        batchId = try values.decode(String.self, forKey: .batchId)
        digest = try values.decode(String.self, forKey: .digest)
        encodingVersion = try values.decode(Int64.self, forKey: .encodingVersion)
        intentDigest = try values.decode(String.self, forKey: .intentDigest)
        resources = try values.decode([ResourceObservation].self, forKey: .resources)
        stepId = try values.decode(String.self, forKey: .stepId)
    }
}

public enum Presence: String, Codable, CaseIterable, Sendable {
    case `amazon`
    case `multiple`
    case `both`
    case `appleOnly`
    case `immichOnly`
    case `partial`
    case `unverified`
}

public struct PreviewChoice: Codable, Sendable {
    public var cacheId: String
    public var capturedAt: Date?
    public var disabledReason: String?
    public var key: AssetKey
    public var modifiedAt: Date?
    public var name: String
    public var selected: Bool
    public init(cacheId: String, capturedAt: Date? = nil, disabledReason: String? = nil, key: AssetKey, modifiedAt: Date? = nil, name: String, selected: Bool) {
        self.cacheId = cacheId
        self.capturedAt = capturedAt
        self.disabledReason = disabledReason
        self.key = key
        self.modifiedAt = modifiedAt
        self.name = name
        self.selected = selected
    }
}

public struct PreviewRef: Codable, Sendable {
    public var cacheId: String
    public var key: AssetKey
    public var revision: String
    public init(cacheId: String, key: AssetKey, revision: String) {
        self.cacheId = cacheId
        self.key = key
        self.revision = revision
    }
}

public enum PrivateMediaCleanupState: String, Codable, CaseIterable, Sendable {
    case `joining`
    case `needsAttention`
    case `quarantined`
}

public struct PrivateMediaCleanupView: Codable, Sendable {
    public var expectedAttempt: Int64
    public var recoveryID: String?
    public var state: PrivateMediaCleanupState
    public init(expectedAttempt: Int64, recoveryID: String? = nil, state: PrivateMediaCleanupState) {
        self.expectedAttempt = expectedAttempt
        self.recoveryID = recoveryID
        self.state = state
    }
}

public enum ProtectedAuthOutcome: String, Codable, CaseIterable, Sendable {
    case `success`
    case `cancelled`
    case `unavailable`
    case `failed`
}

public struct ProtectedAuthResult: Codable, Sendable {
    public var challengeID: String
    public var outcome: ProtectedAuthOutcome
    public var sceneID: String
    public var scope: String
    public init(challengeID: String, outcome: ProtectedAuthOutcome, sceneID: String, scope: String) {
        self.challengeID = challengeID
        self.outcome = outcome
        self.sceneID = sceneID
        self.scope = scope
    }
}

public struct ProtectedChallenge: Codable, Sendable {
    public var challengeID: String
    public var generation: Int64
    public var purpose: ProtectedPurpose
    public var sceneID: String
    public var scope: String
    public init(challengeID: String, generation: Int64, purpose: ProtectedPurpose, sceneID: String, scope: String) {
        self.challengeID = challengeID
        self.generation = generation
        self.purpose = purpose
        self.sceneID = sceneID
        self.scope = scope
    }
}

public struct ProtectedEntryView: Codable, Sendable {
    public var asset: StoredAsset?
    public var id: String
    public init(asset: StoredAsset? = nil, id: String) {
        self.asset = asset
        self.id = id
    }
}

public struct ProtectedImageAccess: Codable, Sendable {
    public var entryID: String
    public var generation: Int64
    public var grantID: String
    public var kind: ProtectedImageKind
    public var requestID: String
    public var sceneID: String
    public var stagedID: String
    public init(entryID: String, generation: Int64, grantID: String, kind: ProtectedImageKind, requestID: String, sceneID: String, stagedID: String) {
        self.entryID = entryID
        self.generation = generation
        self.grantID = grantID
        self.kind = kind
        self.requestID = requestID
        self.sceneID = sceneID
        self.stagedID = stagedID
    }
}

public struct ProtectedImageAuthority: Codable, Sendable {
    public var entryID: String
    public var grantID: String
    public var kind: ProtectedImageKind
    public var remoteRequest: HttpRequest?
    public init(entryID: String, grantID: String, kind: ProtectedImageKind, remoteRequest: HttpRequest? = nil) {
        self.entryID = entryID
        self.grantID = grantID
        self.kind = kind
        self.remoteRequest = remoteRequest
    }
    private enum CodingKeys: String, CodingKey { case entryID, grantID, kind, remoteRequest }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["entryID", "grantID", "kind", "remoteRequest"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        entryID = try values.decode(String.self, forKey: .entryID)
        grantID = try values.decode(String.self, forKey: .grantID)
        kind = try values.decode(ProtectedImageKind.self, forKey: .kind)
        remoteRequest = try values.decodeIfPresent(HttpRequest.self, forKey: .remoteRequest)
    }
}

public enum ProtectedImageKind: String, Codable, CaseIterable, Sendable {
    case `thumbnail`
    case `preview`
}

public enum ProtectedPurpose: String, Codable, CaseIterable, Sendable {
    case `view`
    case `protect`
}

public struct ProtectedView: Codable, Sendable {
    public var canRecover: Bool
    public var entries: [ProtectedEntryView]?
    public var error: String?
    public var generation: Int64
    public var grantID: String?
    public var image: ProtectedImageAccess?
    public var persistenceUncertain: Bool
    public var purpose: ProtectedPurpose?
    public var sceneID: String?
    public var state: ProtectedViewState
    public init(canRecover: Bool, entries: [ProtectedEntryView]? = [], error: String? = nil, generation: Int64, grantID: String? = nil, image: ProtectedImageAccess? = nil, persistenceUncertain: Bool, purpose: ProtectedPurpose? = nil, sceneID: String? = nil, state: ProtectedViewState) {
        self.canRecover = canRecover
        self.entries = entries
        self.error = error
        self.generation = generation
        self.grantID = grantID
        self.image = image
        self.persistenceUncertain = persistenceUncertain
        self.purpose = purpose
        self.sceneID = sceneID
        self.state = state
    }
}

public enum ProtectedViewState: String, Codable, CaseIterable, Sendable {
    case `locked`
    case `authenticating`
    case `open`
}

public enum ProtectionScenePhase: String, Codable, CaseIterable, Sendable {
    case `background`
    case `active`
    case `inactive`
}

public enum Provider: String, Codable, CaseIterable, Sendable {
    case `apple`
    case `immich`
    case `amazon`
}

public struct RawGap: Codable, Sendable {
    public var bytes: Int64
    public var jpeg: AssetKey
    public var name: String
    public var resumeRaw: AssetKey?
    public var source: AssetKey
    public init(bytes: Int64, jpeg: AssetKey, name: String, resumeRaw: AssetKey? = nil, source: AssetKey) {
        self.bytes = bytes
        self.jpeg = jpeg
        self.name = name
        self.resumeRaw = resumeRaw
        self.source = source
    }
}

public struct RawGapPage: Codable, Sendable {
    public var gaps: [RawGap]
    public var more: Int64?
    public init(gaps: [RawGap] = [], more: Int64? = nil) {
        self.gaps = gaps
        self.more = more
    }
}

public struct RawGapSearch: Codable, Sendable {
    public var after: Int64
    public var destination: GalleryDestinationKey
    public var search: String
    public init(after: Int64, destination: GalleryDestinationKey, search: String) {
        self.after = after
        self.destination = destination
        self.search = search
    }
}

public struct ReceiptCursor: Codable, Sendable {
    public var createdAt: Date
    public var id: String
    public init(createdAt: Date, id: String) {
        self.createdAt = createdAt
        self.id = id
    }
}

public struct ReceiptDetail: Codable, Sendable {
    public var id: String
    public init(id: String) {
        self.id = id
    }
}

public struct ReceiptInfo: Codable, Sendable {
    public var moveBlockers: [String]
    public var receipt: TransferReceipt?
    public init(moveBlockers: [String] = [], receipt: TransferReceipt? = nil) {
        self.moveBlockers = moveBlockers
        self.receipt = receipt
    }
}

public struct ReceiptSummary: Codable, Sendable {
    public var createdAt: Date
    public var destinations: Int64
    public var id: String
    public var intent: TransferIntent
    public var moveBlockers: [String]
    public var names: [String]
    public var phase: TransferPhase
    public var sources: Int64
    public init(createdAt: Date, destinations: Int64, id: String, intent: TransferIntent, moveBlockers: [String] = [], names: [String] = [], phase: TransferPhase, sources: Int64) {
        self.createdAt = createdAt
        self.destinations = destinations
        self.id = id
        self.intent = intent
        self.moveBlockers = moveBlockers
        self.names = names
        self.phase = phase
        self.sources = sources
    }
}

public struct Receipts: Codable, Sendable {
    public var after: ReceiptCursor?
    public var limit: Int64
    public init(after: ReceiptCursor? = nil, limit: Int64) {
        self.after = after
        self.limit = limit
    }
}

public struct RecentDays: Codable, Sendable {
    public var limit: Int64
    public init(limit: Int64) {
        self.limit = limit
    }
}

public struct RecordEntry: Codable, Sendable {
    public var member: OrganizationMember
    public var ordinal: Int64
    public var preview: PreviewRef
    public init(member: OrganizationMember, ordinal: Int64, preview: PreviewRef) {
        self.member = member
        self.ordinal = ordinal
        self.preview = preview
    }
}

public struct RecordGroupPlaceData: Codable, Sendable {
    public var cell: Int64
    public init(cell: Int64) {
        self.cell = cell
    }
    private enum CodingKeys: String, CodingKey { case cell }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["cell"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        cell = try values.decode(Int64.self, forKey: .cell)
    }
}

public struct RecordGroupDuplicateData: Codable, Sendable {
    public var signature: String
    public init(signature: String) {
        self.signature = signature
    }
    private enum CodingKeys: String, CodingKey { case signature }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["signature"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        signature = try values.decode(String.self, forKey: .signature)
    }
}

public struct RecordGroupMapCellData: Codable, Sendable {
    public var column: Int64
    public var level: Int64
    public var row: Int64
    public init(column: Int64, level: Int64, row: Int64) {
        self.column = column
        self.level = level
        self.row = row
    }
    private enum CodingKeys: String, CodingKey { case column, level, row }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["column", "level", "row"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        column = try values.decode(Int64.self, forKey: .column)
        level = try values.decode(Int64.self, forKey: .level)
        row = try values.decode(Int64.self, forKey: .row)
    }
}

public struct RecordGroupNearbyData: Codable, Sendable {
    public var latitude: Double
    public var longitude: Double
    public init(latitude: Double, longitude: Double) {
        self.latitude = latitude
        self.longitude = longitude
    }
    private enum CodingKeys: String, CodingKey { case latitude, longitude }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["latitude", "longitude"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        latitude = try values.decode(Double.self, forKey: .latitude)
        longitude = try values.decode(Double.self, forKey: .longitude)
    }
}

public struct RecordGroupDaysData: Codable, Sendable {
    public var first: Int64
    public var last: Int64
    public init(first: Int64, last: Int64) {
        self.first = first
        self.last = last
    }
    private enum CodingKeys: String, CodingKey { case first, last }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["first", "last"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        first = try values.decode(Int64.self, forKey: .first)
        last = try values.decode(Int64.self, forKey: .last)
    }
}

public struct RecordGroupAssetsData: Codable, Sendable {
    public var ids: [Int64]
    public init(ids: [Int64] = []) {
        self.ids = ids
    }
    private enum CodingKeys: String, CodingKey { case ids }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["ids"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        ids = try values.decode([Int64].self, forKey: .ids)
    }
}

public enum RecordGroup: Codable, Sendable {
    case `place`(RecordGroupPlaceData)
    case `duplicate`(RecordGroupDuplicateData)
    case `recollection`(OrganizationDate)
    case `mapCell`(RecordGroupMapCellData)
    case `nearby`(RecordGroupNearbyData)
    case `days`(RecordGroupDaysData)
    case `assets`(RecordGroupAssetsData)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "place":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .place(try values.decode(RecordGroupPlaceData.self, forKey: .data))
        case "duplicate":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .duplicate(try values.decode(RecordGroupDuplicateData.self, forKey: .data))
        case "recollection":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .recollection(try values.decode(OrganizationDate.self, forKey: .data))
        case "mapCell":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .mapCell(try values.decode(RecordGroupMapCellData.self, forKey: .data))
        case "nearby":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .nearby(try values.decode(RecordGroupNearbyData.self, forKey: .data))
        case "days":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .days(try values.decode(RecordGroupDaysData.self, forKey: .data))
        case "assets":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .assets(try values.decode(RecordGroupAssetsData.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .place(data):
            try values.encode("place", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .duplicate(data):
            try values.encode("duplicate", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .recollection(data):
            try values.encode("recollection", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .mapCell(data):
            try values.encode("mapCell", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .nearby(data):
            try values.encode("nearby", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .days(data):
            try values.encode("days", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .assets(data):
            try values.encode("assets", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct RecordGroupSummary: Codable, Sendable {
    public var count: Int64
    public var cover: PreviewRef?
    public var group: RecordGroup
    public var latitude: Double?
    public var longitude: Double?
    public init(count: Int64, cover: PreviewRef? = nil, group: RecordGroup, latitude: Double? = nil, longitude: Double? = nil) {
        self.count = count
        self.cover = cover
        self.group = group
        self.latitude = latitude
        self.longitude = longitude
    }
}

public enum RenderFormat: String, Codable, CaseIterable, Sendable {
    case `jpeg`
    case `heic`
}

public struct Resource: Codable, Sendable {
    public var destination: Placement
    public var id: String
    public var initial: Fact
    public var initialAlbums: [String]
    public var stepId: String?
    public init(destination: Placement, id: String, initial: Fact, initialAlbums: [String] = [], stepId: String? = nil) {
        self.destination = destination
        self.id = id
        self.initial = initial
        self.initialAlbums = initialAlbums
        self.stepId = stepId
    }
    private enum CodingKeys: String, CodingKey { case destination, id, initial, initialAlbums, stepId }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["destination", "id", "initial", "initialAlbums", "stepId"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        destination = try values.decode(Placement.self, forKey: .destination)
        id = try values.decode(String.self, forKey: .id)
        initial = try values.decode(Fact.self, forKey: .initial)
        initialAlbums = try values.decode([String].self, forKey: .initialAlbums)
        stepId = try values.decodeIfPresent(String.self, forKey: .stepId)
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        try values.encode(destination, forKey: .destination)
        try values.encode(id, forKey: .id)
        try values.encode(initial, forKey: .initial)
        try values.encode(initialAlbums, forKey: .initialAlbums)
        try values.encode(stepId, forKey: .stepId)
    }
}

public struct ResourceObservation: Codable, Sendable {
    public var albums: [String]
    public var fact: Fact
    public init(albums: [String] = [], fact: Fact) {
        self.albums = albums
        self.fact = fact
    }
    private enum CodingKeys: String, CodingKey { case albums, fact }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["albums", "fact"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        albums = try values.decode([String].self, forKey: .albums)
        fact = try values.decode(Fact.self, forKey: .fact)
    }
}

public enum ResourceRole: String, Codable, CaseIterable, Sendable {
    case `image`
    case `rawImage`
    case `video`
    case `liveVideo`
    case `auxiliary`
}

public struct ReversionPrompt: Codable, Sendable {
    public var key: AssetKey
    public var name: String
    public init(key: AssetKey, name: String) {
        self.key = key
        self.name = name
    }
}

public enum Role: String, Codable, CaseIterable, Sendable {
    case `parent`
    case `motion`
}

public enum ScanAccess: String, Codable, CaseIterable, Sendable {
    case `full`
    case `limited`
    case `unavailable`
}

public enum SceneLabel: String, Codable, CaseIterable, Sendable {
    case `documents`
    case `receipts`
    case `qrCodes`
    case `handwriting`
    case `illustrations`
}

public enum SceneSubsystem: String, Codable, CaseIterable, Sendable {
    case `protected`
    case `immichLocked`
    case `immichArchive`
}

public struct ScopeCount: Codable, Sendable {
    public var count: Int64
    public var key: GalleryDestinationKey
    public init(count: Int64, key: GalleryDestinationKey) {
        self.count = count
        self.key = key
    }
}

public enum SearchField: String, Codable, CaseIterable, Sendable {
    case `name`
    case `description`
    case `keyword`
    case `person`
    case `place`
    case `recognizedText`
    case `scene`
    case `camera`
}

public struct SearchFieldCount: Codable, Sendable {
    public var count: Int64
    public var field: SearchField
    public init(count: Int64, field: SearchField) {
        self.count = count
        self.field = field
    }
}

public struct SearchKind: Codable, Sendable {
    public var count: Int64
    public var filter: PhotoFilter
    public init(count: Int64, filter: PhotoFilter) {
        self.count = count
        self.filter = filter
    }
}

public struct SearchOutline: Codable, Sendable {
    public var spec: BrowserOptions
    public init(spec: BrowserOptions) {
        self.spec = spec
    }
}

public struct SearchOutlineReply: Codable, Sendable {
    public var albums: [AlbumSummary]
    public var content: String
    public var fields: [SearchFieldCount]?
    public var kinds: [SearchKind]
    public var media: [MediaKindCount]?
    public var periods: [SearchPeriod]
    public var seq: Int64
    public init(albums: [AlbumSummary] = [], content: String, fields: [SearchFieldCount]? = nil, kinds: [SearchKind] = [], media: [MediaKindCount]? = nil, periods: [SearchPeriod] = [], seq: Int64) {
        self.albums = albums
        self.content = content
        self.fields = fields
        self.kinds = kinds
        self.media = media
        self.periods = periods
        self.seq = seq
    }
}

public struct SearchPeriod: Codable, Sendable {
    public var count: Int64
    public var cover: PreviewRef
    public var phrase: String
    public init(count: Int64, cover: PreviewRef, phrase: String) {
        self.count = count
        self.cover = cover
        self.phrase = phrase
    }
}

public struct SearchSuggestion: Codable, Sendable {
    public var album: AlbumKey?
    public var axis: SuggestionAxis
    public var count: Int64
    public var kind: MediaKind?
    public var label: SceneLabel?
    public var person: PersonKey?
    public var text: String
    public init(album: AlbumKey? = nil, axis: SuggestionAxis, count: Int64, kind: MediaKind? = nil, label: SceneLabel? = nil, person: PersonKey? = nil, text: String) {
        self.album = album
        self.axis = axis
        self.count = count
        self.kind = kind
        self.label = label
        self.person = person
        self.text = text
    }
}

public struct SectionHint: Codable, Sendable {
    public var key: Int64?
    public var seq: Int64
    public init(key: Int64? = nil, seq: Int64) {
        self.key = key
        self.seq = seq
    }
}

public struct SectionPage: Codable, Sendable {
    public var next: Cursor?
    public var sections: [DateSection]
    public var seq: Int64
    public init(next: Cursor? = nil, sections: [DateSection] = [], seq: Int64) {
        self.next = next
        self.sections = sections
        self.seq = seq
    }
}

public enum SelectedConfiguration: String, Codable, CaseIterable, Sendable {
    case `unlinked`
    case `linked`
    case `stacked`
    case `unverified`
}

public struct SelectedVisibilityObservation: Codable, Sendable {
    public var configuration: SelectedConfiguration
    public var configurationDigest: String?
    public var selectedIdentityDigest: String
    public var visibility: ImmichVisibility
    public init(configuration: SelectedConfiguration, configurationDigest: String? = nil, selectedIdentityDigest: String, visibility: ImmichVisibility) {
        self.configuration = configuration
        self.configurationDigest = configurationDigest
        self.selectedIdentityDigest = selectedIdentityDigest
        self.visibility = visibility
    }
}

public struct SelectedVisibilitySummary: Codable, Sendable {
    public var configuration: SelectedConfiguration
    public var visibility: ImmichVisibility
    public init(configuration: SelectedConfiguration, visibility: ImmichVisibility) {
        self.configuration = configuration
        self.visibility = visibility
    }
}

public struct Selection: Codable, Sendable {
    public var id: String
    public var parent: AssetKey
    public init(id: String, parent: AssetKey) {
        self.id = id
        self.parent = parent
    }
    private enum CodingKeys: String, CodingKey { case id, parent }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["id", "parent"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        id = try values.decode(String.self, forKey: .id)
        parent = try values.decode(AssetKey.self, forKey: .parent)
    }
}

public enum SelectionAction: String, Codable, CaseIterable, Sendable {
    case `clear`
    case `share`
    case `shareCurrent`
    case `transfer`
    case `favorite`
    case `pasteEdits`
    case `hideApple`
    case `trashBoth`
    case `trashApple`
    case `trashImmich`
}

public struct SelectionCounts: Codable, Sendable {
    public var actions: [SelectionAction]
    public var assets: Int64
    public var photos: Int64
    public init(actions: [SelectionAction] = [], assets: Int64, photos: Int64) {
        self.actions = actions
        self.assets = assets
        self.photos = photos
    }
}

public struct SemanticHit: Codable, Sendable {
    public var asset: AssetKey
    public var distance: Double
    public var tile: PhotoTile
    public init(asset: AssetKey, distance: Double, tile: PhotoTile) {
        self.asset = asset
        self.distance = distance
        self.tile = tile
    }
}

public struct SemanticHits: Codable, Sendable {
    public var limit: Int64
    public var modelKey: String
    public var spec: BrowserOptions?
    public var vector: [Double]
    public init(limit: Int64, modelKey: String, spec: BrowserOptions? = nil, vector: [Double] = []) {
        self.limit = limit
        self.modelKey = modelKey
        self.spec = spec
        self.vector = vector
    }
}

public struct ShareFile: Codable, Sendable {
    public var name: String
    public var path: String
    public init(name: String, path: String) {
        self.name = name
        self.path = path
    }
}

public struct SharePresentation: Codable, Sendable {
    public var files: [ShareFile]
    public var sourceKeys: [AssetKey]?
    public init(files: [ShareFile] = [], sourceKeys: [AssetKey]? = []) {
        self.files = files
        self.sourceKeys = sourceKeys
    }
}

public enum ShellFailure: Codable, Sendable {
    case `cancelled`
    case `failed`(String)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "cancelled":
            try requireSchemaKeys(decoder, allowed: ["type"])
            self = .cancelled
        case "failed":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .failed(try values.decode(String.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .cancelled:
            try values.encode("cancelled", forKey: .type)
        case let .failed(data):
            try values.encode("failed", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct ShellView: Codable, Sendable {
    public var amazonConnection: AmazonConnection?
    public var amazonConnections: [AmazonConnection]
    public var appleScanActive: Bool
    public var appleScope: String
    public var browser: BrowserOptions
    public var busy: Bool
    public var canTransfer: Bool
    public var connection: ConnectionSettings?
    public var connectionNames: [ConnectionName]
    public var contentChangeIndependentProviders: [Provider]
    public var editClipboard: EditClipboard?
    public var error: String?
    public var immichArchiveView: ImmichArchiveView
    public var immichConnections: [ImmichConnection]
    public var immichLiveResources: ImmichLiveResourcesView?
    public var immichLockedView: ImmichLockedView
    public var immichVisibilityView: ImmichVisibilityView
    public var importNotices: [ImportNotice]
    public var libraryReadiness: LibraryReadiness
    public var liveKeepPrompt: LiveKeepPrompt?
    public var livePlacementCleanup: LivePlacementCleanup?
    public var livePlacementHistory: LivePlacementHistory
    public var livePlacementPrompt: LivePlacementPrompt?
    public var ordinaryLiveActions: [OrdinaryLivePairAction]
    public var ordinaryLiveImagePending: [PairImagePending]
    public var ordinaryLiveImages: [PairImageAccess]
    public var ordinaryLivePairs: [PairPresentation]
    public var ordinaryLiveProgress: OrdinaryLiveReadProgress?
    public var ordinarySelectedGeneration: Int64
    public var ordinarySelectedImages: [OrdinarySelectedImageAccess]
    public var ordinarySelectedPending: [OrdinarySelectedImageRequest]
    public var ordinarySelectedPresentation: [OrdinarySelectedPresentation]
    public var organizationReference: OrganizationDate?
    public var people: OrganizationPeopleView
    public var privateContentRevision: String
    public var privateMediaCleanup: [PrivateMediaCleanupView]
    public var protectedView: ProtectedView
    public var remoteVersion: Version?
    public var serverVersion: String?
    public var status: String
    public init(amazonConnection: AmazonConnection? = nil, amazonConnections: [AmazonConnection] = [], appleScanActive: Bool, appleScope: String, browser: BrowserOptions, busy: Bool, canTransfer: Bool, connection: ConnectionSettings? = nil, connectionNames: [ConnectionName] = [], contentChangeIndependentProviders: [Provider] = [], editClipboard: EditClipboard? = nil, error: String? = nil, immichArchiveView: ImmichArchiveView, immichConnections: [ImmichConnection] = [], immichLiveResources: ImmichLiveResourcesView? = nil, immichLockedView: ImmichLockedView, immichVisibilityView: ImmichVisibilityView, importNotices: [ImportNotice] = [], libraryReadiness: LibraryReadiness, liveKeepPrompt: LiveKeepPrompt? = nil, livePlacementCleanup: LivePlacementCleanup? = nil, livePlacementHistory: LivePlacementHistory, livePlacementPrompt: LivePlacementPrompt? = nil, ordinaryLiveActions: [OrdinaryLivePairAction] = [], ordinaryLiveImagePending: [PairImagePending] = [], ordinaryLiveImages: [PairImageAccess] = [], ordinaryLivePairs: [PairPresentation] = [], ordinaryLiveProgress: OrdinaryLiveReadProgress? = nil, ordinarySelectedGeneration: Int64, ordinarySelectedImages: [OrdinarySelectedImageAccess] = [], ordinarySelectedPending: [OrdinarySelectedImageRequest] = [], ordinarySelectedPresentation: [OrdinarySelectedPresentation] = [], organizationReference: OrganizationDate? = nil, people: OrganizationPeopleView, privateContentRevision: String, privateMediaCleanup: [PrivateMediaCleanupView] = [], protectedView: ProtectedView, remoteVersion: Version? = nil, serverVersion: String? = nil, status: String) {
        self.amazonConnection = amazonConnection
        self.amazonConnections = amazonConnections
        self.appleScanActive = appleScanActive
        self.appleScope = appleScope
        self.browser = browser
        self.busy = busy
        self.canTransfer = canTransfer
        self.connection = connection
        self.connectionNames = connectionNames
        self.contentChangeIndependentProviders = contentChangeIndependentProviders
        self.editClipboard = editClipboard
        self.error = error
        self.immichArchiveView = immichArchiveView
        self.immichConnections = immichConnections
        self.immichLiveResources = immichLiveResources
        self.immichLockedView = immichLockedView
        self.immichVisibilityView = immichVisibilityView
        self.importNotices = importNotices
        self.libraryReadiness = libraryReadiness
        self.liveKeepPrompt = liveKeepPrompt
        self.livePlacementCleanup = livePlacementCleanup
        self.livePlacementHistory = livePlacementHistory
        self.livePlacementPrompt = livePlacementPrompt
        self.ordinaryLiveActions = ordinaryLiveActions
        self.ordinaryLiveImagePending = ordinaryLiveImagePending
        self.ordinaryLiveImages = ordinaryLiveImages
        self.ordinaryLivePairs = ordinaryLivePairs
        self.ordinaryLiveProgress = ordinaryLiveProgress
        self.ordinarySelectedGeneration = ordinarySelectedGeneration
        self.ordinarySelectedImages = ordinarySelectedImages
        self.ordinarySelectedPending = ordinarySelectedPending
        self.ordinarySelectedPresentation = ordinarySelectedPresentation
        self.organizationReference = organizationReference
        self.people = people
        self.privateContentRevision = privateContentRevision
        self.privateMediaCleanup = privateMediaCleanup
        self.protectedView = protectedView
        self.remoteVersion = remoteVersion
        self.serverVersion = serverVersion
        self.status = status
    }
}

public struct SimilarityHit: Codable, Sendable {
    public var asset: AssetKey
    public var distance: Double
    public var revision: String
    public init(asset: AssetKey, distance: Double, revision: String) {
        self.asset = asset
        self.distance = distance
        self.revision = revision
    }
}

public enum StagedImageAuthority: Codable, Sendable {
    case `ordinarySelected`(OrdinarySelectedImageAuthority)
    case `immichLocked`(ImmichLockedImageAuthority)
    case `protected`(ProtectedImageAuthority)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "ordinarySelected":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .ordinarySelected(try values.decode(OrdinarySelectedImageAuthority.self, forKey: .data))
        case "immichLocked":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .immichLocked(try values.decode(ImmichLockedImageAuthority.self, forKey: .data))
        case "protected":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .protected(try values.decode(ProtectedImageAuthority.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .ordinarySelected(data):
            try values.encode("ordinarySelected", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .immichLocked(data):
            try values.encode("immichLocked", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .protected(data):
            try values.encode("protected", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public enum StagedImageAuthorityKind: String, Codable, CaseIterable, Sendable {
    case `ordinarySelected`
    case `immichLocked`
    case `protected`
}

public struct StagedImageReleaseScopeOrdinarySelectedData: Codable, Sendable {
    public var generation: Int64
    public init(generation: Int64) {
        self.generation = generation
    }
    private enum CodingKeys: String, CodingKey { case generation }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["generation"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        generation = try values.decode(Int64.self, forKey: .generation)
    }
}

public struct StagedImageReleaseScopeImmichLockedData: Codable, Sendable {
    public var generation: Int64
    public init(generation: Int64) {
        self.generation = generation
    }
    private enum CodingKeys: String, CodingKey { case generation }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["generation"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        generation = try values.decode(Int64.self, forKey: .generation)
    }
}

public struct StagedImageReleaseScopeProtectedData: Codable, Sendable {
    public var grantID: String?
    public init(grantID: String? = nil) {
        self.grantID = grantID
    }
    private enum CodingKeys: String, CodingKey { case grantID }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["grantID"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        grantID = try values.decodeIfPresent(String.self, forKey: .grantID)
    }
}

public enum StagedImageReleaseScope: Codable, Sendable {
    case `ordinarySelected`(StagedImageReleaseScopeOrdinarySelectedData)
    case `immichLocked`(StagedImageReleaseScopeImmichLockedData)
    case `protected`(StagedImageReleaseScopeProtectedData)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "ordinarySelected":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .ordinarySelected(try values.decode(StagedImageReleaseScopeOrdinarySelectedData.self, forKey: .data))
        case "immichLocked":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .immichLocked(try values.decode(StagedImageReleaseScopeImmichLockedData.self, forKey: .data))
        case "protected":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .protected(try values.decode(StagedImageReleaseScopeProtectedData.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .ordinarySelected(data):
            try values.encode("ordinarySelected", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .immichLocked(data):
            try values.encode("immichLocked", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .protected(data):
            try values.encode("protected", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct StagedImageResult: Codable, Sendable {
    public var freshAppleAsset: StoredAsset?
    public var fullAccess: Bool?
    public var requestID: String
    public var stagedID: String
    public init(freshAppleAsset: StoredAsset? = nil, fullAccess: Bool? = nil, requestID: String, stagedID: String) {
        self.freshAppleAsset = freshAppleAsset
        self.fullAccess = fullAccess
        self.requestID = requestID
        self.stagedID = stagedID
    }
}

public struct StagedImageTicket: Codable, Sendable {
    public var authority: StagedImageAuthority
    public var expectedRevision: String
    public var generation: Int64
    public var key: AssetKey
    public var requestID: String
    public var sceneID: String
    public init(authority: StagedImageAuthority, expectedRevision: String, generation: Int64, key: AssetKey, requestID: String, sceneID: String) {
        self.authority = authority
        self.expectedRevision = expectedRevision
        self.generation = generation
        self.key = key
        self.requestID = requestID
        self.sceneID = sceneID
    }
}

public struct StagedResource: Codable, Sendable {
    public var bytes: Int64
    public var contentIdentifier: String?
    public var mediaType: String
    public var name: String
    public var role: ResourceRole
    public var sha256: String
    public var token: String
    public init(bytes: Int64, contentIdentifier: String? = nil, mediaType: String, name: String, role: ResourceRole, sha256: String, token: String) {
        self.bytes = bytes
        self.contentIdentifier = contentIdentifier
        self.mediaType = mediaType
        self.name = name
        self.role = role
        self.sha256 = sha256
        self.token = token
    }
    private enum CodingKeys: String, CodingKey { case bytes, contentIdentifier, mediaType, name, role, sha256, token }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["bytes", "contentIdentifier", "mediaType", "name", "role", "sha256", "token"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        bytes = try values.decode(Int64.self, forKey: .bytes)
        contentIdentifier = try values.decodeIfPresent(String.self, forKey: .contentIdentifier)
        mediaType = try values.decode(String.self, forKey: .mediaType)
        name = try values.decode(String.self, forKey: .name)
        role = try values.decode(ResourceRole.self, forKey: .role)
        sha256 = try values.decode(String.self, forKey: .sha256)
        token = try values.decode(String.self, forKey: .token)
    }
}

public struct Step: Codable, Sendable {
    public var id: String
    public var outcome: Outcome
    public var resourceId: String
    public init(id: String, outcome: Outcome, resourceId: String) {
        self.id = id
        self.outcome = outcome
        self.resourceId = resourceId
    }
    private enum CodingKeys: String, CodingKey { case id, outcome, resourceId }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["id", "outcome", "resourceId"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        id = try values.decode(String.self, forKey: .id)
        outcome = try values.decode(Outcome.self, forKey: .outcome)
        resourceId = try values.decode(String.self, forKey: .resourceId)
    }
}

public struct StepRef: Codable, Sendable {
    public var batchId: String
    public var intentDigest: String
    public var retiredOutcomesDigest: String
    public var stepId: String
    public init(batchId: String, intentDigest: String, retiredOutcomesDigest: String, stepId: String) {
        self.batchId = batchId
        self.intentDigest = intentDigest
        self.retiredOutcomesDigest = retiredOutcomesDigest
        self.stepId = stepId
    }
    private enum CodingKeys: String, CodingKey { case batchId, intentDigest, retiredOutcomesDigest, stepId }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["batchId", "intentDigest", "retiredOutcomesDigest", "stepId"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        batchId = try values.decode(String.self, forKey: .batchId)
        intentDigest = try values.decode(String.self, forKey: .intentDigest)
        retiredOutcomesDigest = try values.decode(String.self, forKey: .retiredOutcomesDigest)
        stepId = try values.decode(String.self, forKey: .stepId)
    }
}

public struct StoredAlbum: Codable, Sendable {
    public var key: AlbumKey
    public var members: [AssetKey]
    public var permissions: AlbumPermissions
    public var title: String
    public init(key: AlbumKey, members: [AssetKey] = [], permissions: AlbumPermissions, title: String) {
        self.key = key
        self.members = members
        self.permissions = permissions
        self.title = title
    }
}

public struct StoredAsset: Codable, Sendable {
    public var appleVisibility: AppleVisibility
    public var key: AssetKey
    public var name: String
    public var capturedAt: Date?
    public var modifiedAt: Date?
    public var revision: String
    public var resources: [PhotoResource]
    public var isFavorite: Bool
    public var latitude: Double?
    public var longitude: Double?
    public var inventoryComplete: Bool
    public var isOffline: Bool
    public var deletionBlockers: [String]
    public var immichStack: ImmichStackState
    public var immichStackMembership: ImmichStackMembership?
    public var immichVisibility: ImmichVisibility?
    public var immichParentRevision: String?
    public init(appleVisibility: AppleVisibility = .unknown, key: AssetKey, name: String, capturedAt: Date? = nil, modifiedAt: Date? = nil, revision: String, resources: [PhotoResource] = [], isFavorite: Bool = false, latitude: Double? = nil, longitude: Double? = nil, inventoryComplete: Bool = true, isOffline: Bool = false, deletionBlockers: [String] = [], immichStack: ImmichStackState = .unknown, immichStackMembership: ImmichStackMembership? = nil, immichVisibility: ImmichVisibility? = nil, immichParentRevision: String? = nil) {
        self.appleVisibility = appleVisibility
        self.key = key
        self.name = name
        self.capturedAt = capturedAt
        self.modifiedAt = modifiedAt
        self.revision = revision
        self.resources = resources
        self.isFavorite = isFavorite
        self.latitude = latitude
        self.longitude = longitude
        self.inventoryComplete = inventoryComplete
        self.isOffline = isOffline
        self.deletionBlockers = deletionBlockers
        self.immichStack = immichStack
        self.immichStackMembership = immichStackMembership
        self.immichVisibility = immichVisibility
        self.immichParentRevision = immichParentRevision
    }
}

public struct StoredCollection: Codable, Sendable {
    public var abilities: [CollectionAbility]
    public var children: [AlbumKey]
    public var dateOrder: AlbumDateOrder?
    public var explanation: String?
    public var externalUrl: String?
    public var key: AlbumKey
    public var kind: CollectionKind
    public var parent: AlbumKey?
    public var title: String
    public init(abilities: [CollectionAbility] = [], children: [AlbumKey] = [], dateOrder: AlbumDateOrder? = nil, explanation: String? = nil, externalUrl: String? = nil, key: AlbumKey, kind: CollectionKind, parent: AlbumKey? = nil, title: String) {
        self.abilities = abilities
        self.children = children
        self.dateOrder = dateOrder
        self.explanation = explanation
        self.externalUrl = externalUrl
        self.key = key
        self.kind = kind
        self.parent = parent
        self.title = title
    }
}

public enum SuggestionAxis: String, Codable, CaseIterable, Sendable {
    case `person`
    case `place`
    case `keyword`
    case `album`
    case `kind`
    case `label`
    case `year`
}

public struct SuggestionReply: Codable, Sendable {
    public var seq: Int64
    public var suggestions: [SearchSuggestion]
    public init(seq: Int64, suggestions: [SearchSuggestion] = []) {
        self.seq = seq
        self.suggestions = suggestions
    }
}

public struct SuggestionSearch: Codable, Sendable {
    public var axes: [SuggestionAxis]
    public var limit: Int64
    public var spec: BrowserOptions
    public var word: String
    public init(axes: [SuggestionAxis] = [], limit: Int64, spec: BrowserOptions, word: String) {
        self.axes = axes
        self.limit = limit
        self.spec = spec
        self.word = word
    }
}

public struct TextCanarySpec: Codable, Sendable {
    public var embedding: [Double]
    public var query: String
    public init(embedding: [Double] = [], query: String) {
        self.embedding = embedding
        self.query = query
    }
}

public struct TilePage: Codable, Sendable {
    public var seq: Int64
    public var tiles: [PhotoTile]
    public init(seq: Int64, tiles: [PhotoTile] = []) {
        self.seq = seq
        self.tiles = tiles
    }
}

public struct TransferBundle: Codable, Sendable {
    public var assets: [StoredAsset]
    public var files: [TransferFile]
    public init(assets: [StoredAsset] = [], files: [TransferFile] = []) {
        self.assets = assets
        self.files = files
    }
}

public struct TransferFile: Codable, Sendable {
    public var resource: PhotoResource
    public var path: String
    public var signature: FileSignature
    public init(resource: PhotoResource, path: String, signature: FileSignature) {
        self.resource = resource
        self.path = path
        self.signature = signature
    }
}

public enum TransferIntent: String, Codable, CaseIterable, Sendable {
    case `copy`
    case `move`
}

public enum TransferPhase: String, Codable, CaseIterable, Sendable {
    case `copying`
    case `copied`
    case `deletingSource`
    case `moved`
    case `deletionUncertain`
}

public struct TransferReceipt: Codable, Sendable {
    public var createdAt: Date
    public var destination: [StoredAsset]
    public var destinationProvider: Provider
    public var destinationScope: String
    public var id: String
    public var intent: TransferIntent
    public var phase: TransferPhase
    public var signatures: [FileSignature]
    public var source: [StoredAsset]
    public init(createdAt: Date, destination: [StoredAsset] = [], destinationProvider: Provider, destinationScope: String, id: String, intent: TransferIntent, phase: TransferPhase, signatures: [FileSignature] = [], source: [StoredAsset] = []) {
        self.createdAt = createdAt
        self.destination = destination
        self.destinationProvider = destinationProvider
        self.destinationScope = destinationScope
        self.id = id
        self.intent = intent
        self.phase = phase
        self.signatures = signatures
        self.source = source
    }
}

public struct TransferTarget: Codable, Sendable {
    public var acceptsMove: Bool
    public var connection: GalleryDestinationKey?
    public var provider: Provider
    public var scopedTransfer: Bool
    public init(acceptsMove: Bool, connection: GalleryDestinationKey? = nil, provider: Provider, scopedTransfer: Bool) {
        self.acceptsMove = acceptsMove
        self.connection = connection
        self.provider = provider
        self.scopedTransfer = scopedTransfer
    }
}

public enum TrashAction: String, Codable, CaseIterable, Sendable {
    case `trash`
    case `restore`
}

public struct TrashCounts: Codable, Sendable {
    public var pending: Int64
    public var pendingApple: Int64
    public var scopes: [ScopeCount]
    public var verified: GalleryDestinationKey?
    public init(pending: Int64, pendingApple: Int64, scopes: [ScopeCount] = [], verified: GalleryDestinationKey? = nil) {
        self.pending = pending
        self.pendingApple = pendingApple
        self.scopes = scopes
        self.verified = verified
    }
}

public struct TrashIdentity: Codable, Sendable {
    public var checksum: String
    public var createdAt: String
    public var key: AssetKey
    public var livePhotoVideoId: String?
    public var mediaType: String
    public var modifiedAt: String
    public var name: String
    public init(checksum: String, createdAt: String, key: AssetKey, livePhotoVideoId: String? = nil, mediaType: String, modifiedAt: String, name: String) {
        self.checksum = checksum
        self.createdAt = createdAt
        self.key = key
        self.livePhotoVideoId = livePhotoVideoId
        self.mediaType = mediaType
        self.modifiedAt = modifiedAt
        self.name = name
    }
}

public struct TrashItem: Codable, Sendable {
    public var asset: StoredAsset
    public var identity: TrashIdentity
    public init(asset: StoredAsset, identity: TrashIdentity) {
        self.asset = asset
        self.identity = identity
    }
}

public struct TrashOperation: Codable, Sendable {
    public var action: TrashAction
    public var assets: [TrashIdentity]
    public var id: String
    public var scope: String
    public init(action: TrashAction, assets: [TrashIdentity] = [], id: String, scope: String) {
        self.action = action
        self.assets = assets
        self.id = id
        self.scope = scope
    }
}

public struct TrashPage: Codable, Sendable {
    public var after: Int64?
    public var limit: Int64
    public var scope: GalleryDestinationKey
    public init(after: Int64? = nil, limit: Int64, scope: GalleryDestinationKey) {
        self.after = after
        self.limit = limit
        self.scope = scope
    }
}

public struct TrashPrompt: Codable, Sendable {
    public var action: TrashAction
    public var address: String
    public var appleKeys: [AssetKey]
    public var names: [String]
    public var retentionDays: Int64?
    public init(action: TrashAction, address: String, appleKeys: [AssetKey] = [], names: [String] = [], retentionDays: Int64? = nil) {
        self.action = action
        self.address = address
        self.appleKeys = appleKeys
        self.names = names
        self.retentionDays = retentionDays
    }
}

public struct TrashRow: Codable, Sendable {
    public var item: TrashItem
    public var ordinal: Int64
    public var verified: Bool
    public init(item: TrashItem, ordinal: Int64, verified: Bool) {
        self.item = item
        self.ordinal = ordinal
        self.verified = verified
    }
}

public struct TrashWindow: Codable, Sendable {
    public var next: Int64?
    public var rows: [TrashRow]
    public init(next: Int64? = nil, rows: [TrashRow] = []) {
        self.next = next
        self.rows = rows
    }
}

public struct Trips: Codable, Sendable {
    public var limit: Int64
    public init(limit: Int64) {
        self.limit = limit
    }
}

public struct UnifiedPhoto: Codable, Sendable {
    public var assets: [StoredAsset]
    public var presence: Presence
    public init(assets: [StoredAsset] = [], presence: Presence) {
        self.assets = assets
        self.presence = presence
    }
}

public struct UnstartedClosure: Codable, Sendable {
    public var currentGraph: [ResourceObservation]
    public var digest: String
    public var formatVersion: Int64
    public var id: String
    public var references: [StepRef]
    public init(currentGraph: [ResourceObservation] = [], digest: String, formatVersion: Int64, id: String, references: [StepRef] = []) {
        self.currentGraph = currentGraph
        self.digest = digest
        self.formatVersion = formatVersion
        self.id = id
        self.references = references
    }
    private enum CodingKeys: String, CodingKey { case currentGraph, digest, formatVersion, id, references }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["currentGraph", "digest", "formatVersion", "id", "references"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        currentGraph = try values.decode([ResourceObservation].self, forKey: .currentGraph)
        digest = try values.decode(String.self, forKey: .digest)
        formatVersion = try values.decode(Int64.self, forKey: .formatVersion)
        id = try values.decode(String.self, forKey: .id)
        references = try values.decode([StepRef].self, forKey: .references)
    }
}

public struct UploadForgetPrompt: Codable, Sendable {
    public var key: AssetKey
    public var name: String
    public init(key: AssetKey, name: String) {
        self.key = key
        self.name = name
    }
}

public struct UploadIntent: Codable, Sendable {
    public var liveId: String?
    public var resource: PhotoResource
    public var scope: String
    public var signature: FileSignature
    public var source: StoredAsset
    public var token: String
    public init(liveId: String? = nil, resource: PhotoResource, scope: String, signature: FileSignature, source: StoredAsset, token: String) {
        self.liveId = liveId
        self.resource = resource
        self.scope = scope
        self.signature = signature
        self.source = source
        self.token = token
    }
    private enum CodingKeys: String, CodingKey { case liveId, resource, scope, signature, source, token }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["liveId", "resource", "scope", "signature", "source", "token"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        liveId = try values.decodeIfPresent(String.self, forKey: .liveId)
        resource = try values.decode(PhotoResource.self, forKey: .resource)
        scope = try values.decode(String.self, forKey: .scope)
        signature = try values.decode(FileSignature.self, forKey: .signature)
        source = try values.decode(StoredAsset.self, forKey: .source)
        token = try values.decode(String.self, forKey: .token)
    }
}

public struct UploadIntentForgetPrompt: Codable, Sendable {
    public var name: String
    public var scope: String
    public var token: String
    public init(name: String, scope: String, token: String) {
        self.name = name
        self.scope = scope
        self.token = token
    }
}

public struct UploadPart: Codable, Sendable {
    public var field: String
    public var filename: String
    public var path: String
    public init(field: String, filename: String, path: String) {
        self.field = field
        self.filename = filename
        self.path = path
    }
}

public enum UploadPhase: String, Codable, CaseIterable, Sendable {
    case `metadataPending`
    case `metadataStarted`
}

public struct UploadResumePrompt: Codable, Sendable {
    public var key: AssetKey
    public var name: String
    public var source: StoredAsset
    public init(key: AssetKey, name: String, source: StoredAsset) {
        self.key = key
        self.name = name
        self.source = source
    }
}

public struct Version: Codable, Sendable {
    public var major: Int64
    public var minor: Int64
    public var patch: Int64
    public init(major: Int64, minor: Int64, patch: Int64) {
        self.major = major
        self.minor = minor
        self.patch = patch
    }
}

public struct ViewerAnchor: Codable, Sendable {
    public var grouping: Grouping
    public var key: AssetKey
    public var spec: BrowserOptions
    public init(grouping: Grouping, key: AssetKey, spec: BrowserOptions) {
        self.grouping = grouping
        self.key = key
        self.spec = spec
    }
}

public struct ViewerItems: Codable, Sendable {
    public var items: [PhotoTile]
    public var seq: Int64
    public init(items: [PhotoTile] = [], seq: Int64) {
        self.items = items
        self.seq = seq
    }
}

public struct ViewerPage: Codable, Sendable {
    public var after: Int64
    public var before: Int64
    public var cursor: Cursor
    public var spec: BrowserOptions
    public init(after: Int64, before: Int64, cursor: Cursor, spec: BrowserOptions) {
        self.after = after
        self.before = before
        self.cursor = cursor
        self.spec = spec
    }
}

public enum VisibilityAction: String, Codable, CaseIterable, Sendable {
    case `hide`
    case `unhide`
}

public struct VisibilityApplyTarget: Codable, Sendable {
    public var expectedWitness: String
    public var freshRevision: String
    public var key: AssetKey
    public init(expectedWitness: String, freshRevision: String, key: AssetKey) {
        self.expectedWitness = expectedWitness
        self.freshRevision = freshRevision
        self.key = key
    }
}

public struct VisibilityIdentity: Codable, Sendable {
    public var creationDate: Double?
    public var mediaSubtypes: Int64
    public var mediaType: Int64
    public var pixelHeight: Int64
    public var pixelWidth: Int64
    public var resources: [VisibilityResource]
    public init(creationDate: Double? = nil, mediaSubtypes: Int64, mediaType: Int64, pixelHeight: Int64, pixelWidth: Int64, resources: [VisibilityResource] = []) {
        self.creationDate = creationDate
        self.mediaSubtypes = mediaSubtypes
        self.mediaType = mediaType
        self.pixelHeight = pixelHeight
        self.pixelWidth = pixelWidth
        self.resources = resources
    }
}

public enum VisibilityObservation: String, Codable, CaseIterable, Sendable {
    case `observedVisible`
    case `observedHidden`
}

public enum VisibilityOutcome: String, Codable, CaseIterable, Sendable {
    case `unknown`
    case `applied`
    case `notApplied`
}

public struct VisibilityResource: Codable, Sendable {
    public var id: String
    public var originalFilename: String
    public var role: ResourceRole
    public init(id: String, originalFilename: String, role: ResourceRole) {
        self.id = id
        self.originalFilename = originalFilename
        self.role = role
    }
}

public struct VisibilityTarget: Codable, Sendable {
    public var key: AssetKey
    public var observation: VisibilityObservation?
    public var witnessDigest: String
    public init(key: AssetKey, observation: VisibilityObservation? = nil, witnessDigest: String) {
        self.key = key
        self.observation = observation
        self.witnessDigest = witnessDigest
    }
}

public struct WindowDelta: Codable, Sendable {
    public var grouping: Grouping
    public var since: Int64
    public var spec: BrowserOptions
    public var visible: [Int64]
    public init(grouping: Grouping, since: Int64, spec: BrowserOptions, visible: [Int64] = []) {
        self.grouping = grouping
        self.since = since
        self.spec = spec
        self.visible = visible
    }
}

public struct WindowDeltaReplyUnchangedData: Codable, Sendable {
    public var seq: Int64
    public init(seq: Int64) {
        self.seq = seq
    }
    private enum CodingKeys: String, CodingKey { case seq }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["seq"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        seq = try values.decode(Int64.self, forKey: .seq)
    }
}

public struct WindowDeltaReplyRowsData: Codable, Sendable {
    public var counts: LibraryCounts?
    public var removed: [Int64]
    public var seq: Int64
    public var tiles: [PhotoTile]
    public init(counts: LibraryCounts? = nil, removed: [Int64] = [], seq: Int64, tiles: [PhotoTile] = []) {
        self.counts = counts
        self.removed = removed
        self.seq = seq
        self.tiles = tiles
    }
    private enum CodingKeys: String, CodingKey { case counts, removed, seq, tiles }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["counts", "removed", "seq", "tiles"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        counts = try values.decodeIfPresent(LibraryCounts.self, forKey: .counts)
        removed = try values.decode([Int64].self, forKey: .removed)
        seq = try values.decode(Int64.self, forKey: .seq)
        tiles = try values.decode([PhotoTile].self, forKey: .tiles)
    }
}

public struct WindowDeltaReplyLayoutData: Codable, Sendable {
    public var seq: Int64
    public init(seq: Int64) {
        self.seq = seq
    }
    private enum CodingKeys: String, CodingKey { case seq }
    public init(from decoder: any Decoder) throws {
        try requireSchemaKeys(decoder, allowed: ["seq"])
        let values = try decoder.container(keyedBy: CodingKeys.self)
        seq = try values.decode(Int64.self, forKey: .seq)
    }
}

public enum WindowDeltaReply: Codable, Sendable {
    case `unchanged`(WindowDeltaReplyUnchangedData)
    case `rows`(WindowDeltaReplyRowsData)
    case `layout`(WindowDeltaReplyLayoutData)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "unchanged":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .unchanged(try values.decode(WindowDeltaReplyUnchangedData.self, forKey: .data))
        case "rows":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .rows(try values.decode(WindowDeltaReplyRowsData.self, forKey: .data))
        case "layout":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .layout(try values.decode(WindowDeltaReplyLayoutData.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .unchanged(data):
            try values.encode("unchanged", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .rows(data):
            try values.encode("rows", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .layout(data):
            try values.encode("layout", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}

public struct WindowLayout: Codable, Sendable {
    public var counts: LibraryCounts
    public var sections: Int64
    public var seq: Int64
    public var total: Int64
    public init(counts: LibraryCounts, sections: Int64, seq: Int64, total: Int64) {
        self.counts = counts
        self.sections = sections
        self.seq = seq
        self.total = total
    }
}

public enum WindowSource: Codable, Sendable {
    case `gallery`
    case `album`(AlbumKey)
    case `albumCandidates`(AlbumKey)
    case `records`(RecordGroup)
    private enum CodingKeys: String, CodingKey { case type, data }
    public init(from decoder: any Decoder) throws {
        let values = try decoder.container(keyedBy: CodingKeys.self)
        switch try values.decode(String.self, forKey: .type) {
        case "gallery":
            try requireSchemaKeys(decoder, allowed: ["type"])
            self = .gallery
        case "album":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .album(try values.decode(AlbumKey.self, forKey: .data))
        case "albumCandidates":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .albumCandidates(try values.decode(AlbumKey.self, forKey: .data))
        case "records":
            try requireSchemaKeys(decoder, allowed: ["type", "data"])
            self = .records(try values.decode(RecordGroup.self, forKey: .data))
        default:
            throw DecodingError.dataCorruptedError(forKey: .type, in: values,
                debugDescription: "Unknown enum tag")
        }
    }
    public func encode(to encoder: any Encoder) throws {
        var values = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .gallery:
            try values.encode("gallery", forKey: .type)
        case let .album(data):
            try values.encode("album", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .albumCandidates(data):
            try values.encode("albumCandidates", forKey: .type)
            try values.encode(data, forKey: .data)
        case let .records(data):
            try values.encode("records", forKey: .type)
            try values.encode(data, forKey: .data)
        }
    }
}
