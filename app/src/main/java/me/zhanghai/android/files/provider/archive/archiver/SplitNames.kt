/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.provider.archive.archiver

/**
 * The names of split (multi-volume) archives, without touching any file:
 *
 * - `name.7z.001`, `.002`, …: 7-Zip, also with om, zip, tar and rar.
 * - `name.part1.rar`, `.part2.rar`, … (or `part01`, `part001`): RAR.
 * - `name.rar`, `name.r00`, `.r01`, … `.r99`, `.s00`, …: old RAR.
 * - `name.z01`, `.z02`, …, `name.zip`: ZIP (Info-ZIP, WinZip, WinRAR); the .zip is the last one.
 *
 * The same rules for the native extractor are in native/om-extract/src/volumes.rs.
 */
object SplitNames {
    /** What a numbered file has to be a piece of: "movie.mp4.001" is not an archive. */
    private val ARCHIVE_EXTENSIONS = setOf(
        "7z", "om", "zip", "rar", "tar", "tgz", "tbz2", "txz", "gz", "bz2", "xz", "zst"
    )

    internal const val MAX_VOLUMES = 10_000

    enum class Kind { NUMBERED, RAR_PARTS, RAR_OLD, ZIP_DISKS }

    /** One volume: [base] is the name of the whole archive ("a.7z"), [number] counts from 0. */
    class Volume(
        val kind: Kind,
        val base: String,
        val number: Int,
        private val prefix: String,
        private val style: String,
        /** The digits of [NUMBERED][Kind.NUMBERED] and [RAR_PARTS][Kind.RAR_PARTS], as written. */
        private val digits: String = "",
        private val width: Int = digits.length
    ) {
        /**
         * "x.7z.1000" and "x.part10.rar" do not tell how the first ones were written (.001, part1
         * or part01): the longest that exists.
         */
        fun withRealWidth(exists: (String) -> Boolean): Volume {
            if (digits.length < 2 || digits[0] == '0') return this
            val shortest = if (kind == Kind.NUMBERED) 3 else 1
            for (width in digits.length downTo shortest) {
                val volume = Volume(kind, base, number, prefix, style, digits, width)
                if (exists(volume.nameOf(0))) return volume
            }
            return if (kind == Kind.NUMBERED) Volume(kind, base, number, prefix, style, digits, 3) else this
        }

        fun nameOf(number: Int): String = when (kind) {
            Kind.NUMBERED -> prefix + (number + 1).toString().padStart(width, '0')
            Kind.RAR_PARTS -> prefix + (number + 1).toString().padStart(width, '0') + style
            Kind.RAR_OLD ->
                if (number == 0) prefix + style
                else prefix + sameCase('r' + (number - 1) / 100) + ((number - 1) % 100).toString().padStart(2, '0')
            Kind.ZIP_DISKS -> prefix + sameCase('z') + (number + 1).toString().padStart(2, '0')
        }

        private fun sameCase(letter: Char): Char = if (style[0].isUpperCase()) letter.uppercaseChar() else letter
    }

    /**
     * The volume [name] says it is, or null. "a.rar" and "a.zip" may be the first and the last of
     * a set: only the files next to them tell ([volumes]).
     */
    fun parse(name: String): Volume? {
        val dot = name.lastIndexOf('.')
        if (dot <= 0 || dot == name.length - 1) return null
        val extension = name.substring(dot + 1)
        val prefix = name.substring(0, dot + 1)
        val stem = name.substring(0, dot)
        val lower = extension.lowercase()
        if (extension.last() in '0'..'9') {
            if (extension.length >= 3 && isNumber(extension)) {
                if (stem.substringAfterLast('.', "").lowercase() !in ARCHIVE_EXTENSIONS) return null
                val number = extension.toIntOrNull()?.takeIf { it in 1..MAX_VOLUMES } ?: return null
                return Volume(Kind.NUMBERED, stem, number - 1, prefix, "", extension)
            }
            // From .t00 on they are found from the first ones, but do not open the set by themselves.
            if (extension.length == 3 && lower[0] in 'r'..'s' && isNumber(extension.substring(1))) {
                val upper = extension[0].isUpperCase()
                val number = (lower[0] - 'r') * 100 + extension.substring(1).toInt() + 1
                val rar = if (upper) "RAR" else "rar"
                return Volume(Kind.RAR_OLD, prefix + rar, number, prefix, rar)
            }
            if (extension.length in 3..5 && lower[0] == 'z' && isNumber(extension.substring(1))) {
                val number = extension.substring(1).toInt().takeIf { it > 0 } ?: return null
                val zip = if (extension[0].isUpperCase()) "ZIP" else "zip"
                return Volume(Kind.ZIP_DISKS, prefix + zip, number - 1, prefix, zip)
            }
            return null
        }
        if (lower == "rar") {
            val partDot = stem.lastIndexOf('.')
            val part = stem.substring(partDot + 1)
            val digits = part.drop(4)
            if (partDot > 0 && part.startsWith("part", true) && digits.length in 1..5 && isNumber(digits)) {
                val number = digits.toInt().takeIf { it > 0 } ?: return null
                return Volume(
                    Kind.RAR_PARTS, stem.substring(0, partDot) + "." + extension, number - 1,
                    stem.substring(0, partDot + 5), ".$extension", digits
                )
            }
            return Volume(Kind.RAR_OLD, name, 0, prefix, extension)
        }
        if (lower == "zip") return Volume(Kind.ZIP_DISKS, name, -1, prefix, extension)
        return null
    }

    private fun isNumber(text: String): Boolean = text.isNotEmpty() && text.all { it in '0'..'9' }

    /** The volume [number], from 0, of an archive cut in pieces: "a.7z.001". */
    fun numberedName(archiveName: String, number: Int): String =
        "$archiveName.${(number + 1).toString().padStart(3, '0')}"

    /** Whether [name] is one of the volumes that [numberedName] gives, whatever its number. */
    fun isNumberedVolumeOf(name: String, archiveName: String): Boolean {
        val volume = parse(name) ?: return false
        return volume.kind == Kind.NUMBERED && volume.base.equals(archiveName, true)
    }

    /** Whether the name alone says it is a piece of an archive ("a.zip" and "a.rar" do not). */
    fun isVolume(name: String): Boolean {
        val volume = parse(name) ?: return false
        return !(volume.kind == Kind.RAR_OLD && volume.number == 0) &&
            !(volume.kind == Kind.ZIP_DISKS && volume.number < 0)
    }

    /** "a.7z" for "a.7z.003", "a.rar" for "a.part2.rar"; [name] itself when it is not a volume. */
    fun archiveName(name: String): String = if (isVolume(name)) parse(name)!!.base else name

    /** [names] in reading order; [missing] is a volume that is not there although a later one is. */
    class Volumes(val kind: Kind, val names: List<String>, val missing: String?)

    /**
     * All the volumes of the archive that [name] belongs to, or null when it is not split.
     * [exists] tells whether there is a file with that name in the same folder.
     */
    fun volumes(name: String, exists: (String) -> Boolean): Volumes? {
        val volume = parse(name)?.withRealWidth { it == name || exists(it) } ?: return null
        val names = mutableListOf<String>()
        var missing: String? = null
        // ZIP: all but the last, which is the .zip.
        while (names.size < MAX_VOLUMES) {
            val next = volume.nameOf(names.size)
            if (next != name && !exists(next)) {
                // Before the file that was opened there is a hole; after it, look a little ahead.
                val number = names.size
                val ahead = if (isVolume(name)) 3 else 1
                if (number < volume.number || (1..ahead).any { exists(volume.nameOf(number + it)) }) missing = next
                break
            }
            names += next
        }
        if (volume.kind == Kind.ZIP_DISKS) {
            if (names.isEmpty() && missing == null) return null
            val last = if (volume.number < 0) name else volume.base
            if (last == name || exists(last)) names += last else missing = missing ?: last
        }
        if (names.size < 2 && missing == null && !isVolume(name)) return null
        return Volumes(volume.kind, names, missing)
    }
}
