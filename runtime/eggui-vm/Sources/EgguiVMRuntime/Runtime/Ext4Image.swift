import Darwin
import Foundation

/// Cheap structural validation of an ext4 image file.
///
/// The helper never reformats an existing home or writable layer. Before
/// trusting one it checks the superblock magic (offset 1024 + 56, value
/// `0xEF53`) instead of parsing the whole filesystem, which would be both slow
/// and unnecessary for a "is this the file we think it is" guard.
public enum Ext4Image {
    public static let superblockOffset: UInt64 = 1024
    public static let magicOffset: UInt64 = 1024 + 56
    public static let magic: UInt16 = 0xEF53

    /// True when `path` exists, is a regular file and starts with an ext4
    /// superblock. Symlinks must already have been resolved by `PathGuard`.
    public static func isValid(_ path: String) -> Bool {
        var info = stat()
        guard stat(path, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG, info.st_size > 2048 else {
            return false
        }
        guard let handle = FileHandle(forReadingAtPath: path) else { return false }
        defer { try? handle.close() }
        do {
            try handle.seek(toOffset: magicOffset)
            guard let data = try handle.read(upToCount: 2), data.count == 2 else { return false }
            let value = UInt16(data[data.startIndex]) | (UInt16(data[data.startIndex + 1]) << 8)
            return value == magic
        } catch {
            return false
        }
    }
}
