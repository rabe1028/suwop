import Darwin
import Foundation
import Photos

private func footprint() throws -> UInt64 {
    var info = task_vm_info_data_t()
    var count = mach_msg_type_number_t(MemoryLayout.size(ofValue: info) / MemoryLayout<integer_t>.stride)
    let status = withUnsafeMutablePointer(to: &info) { pointer in
        pointer.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
            task_info(mach_task_self_, task_flavor_t(TASK_VM_INFO), $0, &count)
        }
    }
    guard status == KERN_SUCCESS else { throw ProbeError.footprint }
    return info.phys_footprint
}

struct Memory: Codable {
    let beforeBytes: UInt64
    var observerCount: Int?
    var observerBytes: UInt64?
    var scannerCount: Int?
    var bothBytes: UInt64?
    var enumeratedBytes: UInt64?
    var releasedBytes: UInt64?

    init(control: Bool) throws {
        beforeBytes = try footprint()
        guard !control else {
            releasedBytes = try footprint()
            return
        }
        try autoreleasepool {
            let all = PHFetchOptions()
            all.includeHiddenAssets = true
            all.includeAllBurstAssets = true
            let observer = PHAsset.fetchAssets(with: all)
            observerCount = observer.count
            observerBytes = try footprint()

            let options = PHFetchOptions()
            options.predicate = NSPredicate(
                format: "mediaType == %d OR mediaType == %d",
                PHAssetMediaType.image.rawValue,
                PHAssetMediaType.video.rawValue
            )
            options.includeHiddenAssets = false
            options.includeAllBurstAssets = true
            options.sortDescriptors = [NSSortDescriptor(key: "creationDate", ascending: false)]
            let scanner = PHAsset.fetchAssets(with: options)
            scannerCount = scanner.count
            bothBytes = try footprint()
            for index in 0 ..< scanner.count {
                autoreleasepool { _ = scanner.object(at: index).localIdentifier }
            }
            enumeratedBytes = try withExtendedLifetime((observer, scanner)) { try footprint() }
        }
        releasedBytes = try footprint()
    }
}
