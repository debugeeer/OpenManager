/*
 * Copyright (c) 2020 Hai Zhang <dreaming.in.code.zh@gmail.com>
 * All Rights Reserved.
 */

package me.zhanghai.android.files.provider.archive

import java8.nio.file.NoSuchFileException
import java8.nio.file.Path
import java8.nio.file.ProviderMismatchException
import java8.nio.file.attribute.BasicFileAttributes
import me.zhanghai.android.files.app.application
import me.zhanghai.android.files.provider.common.isDirectory
import me.zhanghai.android.files.provider.common.readAttributes
import me.zhanghai.android.files.provider.linux.AppStoragePaths
import me.zhanghai.android.files.provider.linux.LinuxPath
import me.zhanghai.android.files.provider.root.isFileServiceInUse
import java.io.IOException

fun Path.archiveAddPassword(password: String) {
    this as? ArchivePath ?: throw ProviderMismatchException(toString())
    fileSystem.addPassword(password)
}

/** Passwords typed for this archive while browsing it (the native extractor reuses them). */
val Path.archivePasswords: List<String>
    get() {
        this as? ArchivePath ?: throw ProviderMismatchException(toString())
        return fileSystem.passwordsSnapshot()
    }

val Path.archiveFile: Path
    get() {
        this as? ArchivePath ?: throw ProviderMismatchException(toString())
        return fileSystem.archiveFile
    }

fun Path.archiveRefresh() {
    this as? ArchivePath ?: throw ProviderMismatchException(toString())
    fileSystem.refresh()
}

fun Path.createArchiveRootPath(): Path =
    ArchiveFileSystemProvider.getOrNewFileSystem(this).rootDirectory

/** The real file behind an archive path: the outer archive for one nested in another. */
val Path.outermostArchiveFile: Path
    get() {
        var file = archiveFile
        while (file.isArchivePath) file = file.archiveFile
        return file
    }

/**
 * An archive path whose archive (or the outer one) was deleted or moved meanwhile, e.g. from the
 * other panel. Only local files are checked (a stat): a server or a SAF folder is never asked.
 * It may have to ask the file service (root or Shizuku), so it is not for the main thread: see
 * [isArchiveGoneAtOnce].
 */
fun Path.isArchiveGone(): Boolean =
    isArchiveGoneAtOnce() ?: try {
        isGoneForFileService(outermostArchiveFile)
    } catch (_: Throwable) {
        false
    }

/**
 * [isArchiveGone] with only what the app itself can see. Null when that is not enough: an archive
 * in Android/data of another app does not exist for java.io.File, it is there for the file service.
 */
fun Path.isArchiveGoneAtOnce(): Boolean? {
    if (!isArchivePath) return false
    return try {
        val outer = outermostArchiveFile
        when {
            outer !is LinuxPath || outer.toFile().exists() -> false
            outer.isRootRequired(true) -> null
            else -> true
        }
    } catch (_: Throwable) {
        false
    }
}

private fun isGoneForFileService(file: Path): Boolean =
    try {
        file.readAttributes(BasicFileAttributes::class.java)
        false
    } catch (e: IOException) {
        isGoneError(
            e, AppStoragePaths.isOfAnotherApp(file.toString(), application.packageName),
            isFileServiceInUse
        )
    }

/**
 * Whether [error], from reading the attributes of a file, means that it was deleted. For a file
 * [isHiddenFromApp] Android says the same to the app when it is there: only the service knows.
 */
internal fun isGoneError(
    error: IOException,
    isHiddenFromApp: Boolean,
    isFileServiceInUse: Boolean
): Boolean = error is NoSuchFileException && (!isHiddenFromApp || isFileServiceInUse)

/**
 * The nearest folder that still exists above the archive of [this] (null if none): for the app
 * itself, or also for the file service with [askFileService] (not on the main thread).
 */
fun Path.existingFolderAboveArchive(askFileService: Boolean = false): Path? {
    var dir: Path? = try { outermostArchiveFile.parent } catch (_: Throwable) { null }
    while (dir != null) {
        if (dir is LinuxPath && (if (askFileService) dir.isDirectory() else dir.toFile().isDirectory)) break
        dir = dir.parent
    }
    return dir
}
