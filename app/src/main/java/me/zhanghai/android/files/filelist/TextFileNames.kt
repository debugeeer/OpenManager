/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.filelist

/** Which files open in the text editor going by their name alone. */
object TextFileNames {
    private val binaryExtensions = setOf(
        "ttf", "otf", "woff", "woff2", "ttc", "eot",
        "apk", "apks", "xapk", "jar", "zip", "rar", "7z", "om", "tar", "gz", "xz",
        "dex", "so", "dll", "exe", "bin", "dat", "o", "a",
        "png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "psd",
        "mp3", "ogg", "wav", "flac", "m4a", "aac",
        "mp4", "mkv", "avi", "mov", "flv", "webm",
        "pdf", "db", "sqlite", "arsc",
        "epub", "fb2", "djvu", "djv", "chm", "mobi", "azw", "azw3", "cbr", "cbz",
        "doc", "docx", "dot", "dotx", "rtf", "mht", "mhtm", "mhtml"
    )

    private val textExtensions = setOf(
        "txt", "log", "md", "markdown", "json", "xml", "html", "htm", "css",
        "js", "ts", "jsx", "tsx", "py", "c", "cpp", "cc", "cxx", "h", "hpp",
        "java", "kt", "kts", "rs", "go", "php", "sql", "gradle", "properties",
        "conf", "ini", "env", "rc", "yaml", "yml", "toml", "csv", "tsv",
        "smali", "bat", "cmd", "sh", "bash", "zsh", "svg", "vue", "dart",
        "lua", "rb", "swift", "cmake", "proto", "diff", "patch", "info",
        "cfg", "nfo", "prop", "list"
    )

    private val commonExtensionless = setOf(
        "readme", "license", "licence", "copying", "authors", "contributors",
        "changelog", "news", "install", "todo", "makefile", "dockerfile",
        "gemfile", "rakefile", "vagrantfile", "procfile", "hosts", "resolv.conf",
        "group", "passwd", "shadow", "gshadow", "fstab", "prop", "rc"
    )

    /** Null when only the content of the file can tell. */
    fun isText(fileName: String): Boolean? {
        val name = fileName.lowercase()
        val ext = name.substringAfterLast('.', "")
        return when {
            ext in binaryExtensions -> false
            ext in textExtensions -> true
            name in commonExtensionless -> true
            ext.isEmpty() -> false
            else -> null
        }
    }
}
