/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.provider.archive.archiver

import me.zhanghai.android.libarchive.Archive

/**
 * What "Create archive" can write, all of it with the bundled libarchive: [format] and [filter] are
 * its codes. The compressors that hold one file and no names ([isSingleFile]) are its raw format.
 */
enum class ArchiveFormat(
    val extension: String,
    val format: Int,
    val filter: Int,
    val isSingleFile: Boolean = false
) {
    ZIP("zip", Archive.FORMAT_ZIP, Archive.FILTER_NONE),
    SEVEN_Z("7z", Archive.FORMAT_7ZIP, Archive.FILTER_NONE),
    /** OpenManager's own extension: a 7z inside, which 7-Zip opens too. */
    OM("om", Archive.FORMAT_7ZIP, Archive.FILTER_NONE),
    TAR("tar", Archive.FORMAT_TAR, Archive.FILTER_NONE),
    TAR_GZ("tar.gz", Archive.FORMAT_TAR, Archive.FILTER_GZIP),
    TAR_XZ("tar.xz", Archive.FORMAT_TAR, Archive.FILTER_XZ),
    TAR_ZST("tar.zst", Archive.FORMAT_TAR, Archive.FILTER_ZSTD),
    TAR_BZ2("tar.bz2", Archive.FORMAT_TAR, Archive.FILTER_BZIP2),
    TAR_LZ4("tar.lz4", Archive.FORMAT_TAR, Archive.FILTER_LZ4),
    GZ("gz", Archive.FORMAT_RAW, Archive.FILTER_GZIP, true),
    XZ("xz", Archive.FORMAT_RAW, Archive.FILTER_XZ, true),
    ZST("zst", Archive.FORMAT_RAW, Archive.FILTER_ZSTD, true),
    BZ2("bz2", Archive.FORMAT_RAW, Archive.FILTER_BZIP2, true),
    LZ4("lz4", Archive.FORMAT_RAW, Archive.FILTER_LZ4, true);

    val isPasswordSupported: Boolean
        get() = this == ZIP

    val isSplitSupported: Boolean
        get() = this == ZIP || format == Archive.FORMAT_7ZIP

    /** A plain tar compresses nothing. */
    val hasLevel: Boolean
        get() = this != TAR

    companion object {
        /**
         * The name of the file inside a single file compressor: "a.txt" for "a.txt.xz". libarchive
         * calls it "data", as these formats have no names. Null when [archiveName] is not one.
         */
        fun singleFileName(archiveName: String): String? {
            val format = entries.firstOrNull { it.isSingleFile && archiveName.endsWith(".${it.extension}", true) }
                ?: return null
            val name = archiveName.dropLast(format.extension.length + 1)
            return name.takeIf { it.isNotEmpty() && it != "." && it != ".." && !it.endsWith(".tar", true) }
        }
    }
}
