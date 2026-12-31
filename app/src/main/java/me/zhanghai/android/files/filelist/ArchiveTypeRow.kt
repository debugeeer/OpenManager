/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.filelist

/** Which formats of "Create archive" are next to the arrow that shows the rest of them. */
object ArchiveTypeRow {
    /** The cells of a row, the arrow being the last one. */
    const val COLUMNS = 4

    private const val TYPES = COLUMNS - 1

    /**
     * The [preferred] formats, with [checked] in place of the last one when it is not one of them.
     * [offered] are all that can be chosen now, in their order: the first ones fill the row if a
     * preferred one is not there (.7z before Android 7).
     */
    fun of(offered: List<Int>, preferred: List<Int>, checked: Int): List<Int> {
        val row = (preferred.filter { it in offered } + offered.filter { it !in preferred }).take(TYPES)
        return if (checked in row || checked !in offered) row else row.dropLast(1) + checked
    }
}
