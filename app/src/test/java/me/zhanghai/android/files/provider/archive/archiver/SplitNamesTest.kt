/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.provider.archive.archiver

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SplitNamesTest {
    private fun volumes(name: String, vararg files: String) = SplitNames.volumes(name) { it in files }

    private fun check(files: List<String>, vararg openedFrom: String) {
        for (name in openedFrom) {
            val found = SplitNames.volumes(name) { it in files }!!
            assertTrue("$name: ${found.names.size} volumes, from ${found.names.firstOrNull()}", files == found.names)
            assertNull(name, found.missing)
        }
    }

    @Test
    fun everyStyleOpensFromAnyVolume() {
        check(listOf("a b.7z.001", "a b.7z.002", "a b.7z.003"), "a b.7z.001", "a b.7z.002", "a b.7z.003")
        check(listOf("a.tar.gz.0001", "a.tar.gz.0002"), "a.tar.gz.0002")
        check(listOf("x.part1.rar", "x.part2.rar"), "x.part1.rar", "x.part2.rar")
        check((1..11).map { "X.Part%02d.RAR".format(it) }, "X.Part01.RAR", "X.Part11.RAR")
        check(listOf("x.rar", "x.r00", "x.r01"), "x.rar", "x.r00", "x.r01")
        check(listOf("X.RAR", "X.R00"), "X.RAR", "X.R00")
        check(listOf("x.z01", "x.z02", "x.zip"), "x.zip", "x.z01", "x.z02")
        // More than 100 old RAR volumes: .r99 is followed by .s00.
        val long = listOf("x.rar") + (0..99).map { "x.r%02d".format(it) } + "x.s00"
        check(long, "x.rar", "x.s00")
        // The number grows past its width: .999 is followed by .1000, part9 by part10.
        check((1..12).map { "x.part$it.rar" }, "x.part1.rar", "x.part9.rar", "x.part10.rar")
        check((1..12).map { "x.part%02d.rar".format(it) }, "x.part10.rar")
        check((1..1001).map { "x.7z.%03d".format(it) }, "x.7z.001", "x.7z.1000")
    }

    @Test
    fun ordinaryFilesAreNotSplit() {
        for (name in listOf("a.zip", "a.rar", "a.7z", "a.txt", "a", ".001", "a.", "movie.mp4.001", "v1.0.001", "x.partA.rar")) {
            assertNull(name, volumes(name, name, "b.zip"))
            assertFalse(name, SplitNames.isVolume(name))
            assertEquals(name, SplitNames.archiveName(name))
        }
        // The same name with other extensions around.
        assertNull(volumes("a.zip", "a.zip", "a.rar", "a.7z"))
    }

    @Test
    fun missingVolumesAreNamed() {
        assertEquals("x.7z.002", volumes("x.7z.001", "x.7z.001", "x.7z.003")!!.missing)
        assertEquals("x.7z.001", volumes("x.7z.002", "x.7z.002", "x.7z.003")!!.missing)
        assertEquals("x.part1.rar", volumes("x.part3.rar", "x.part2.rar", "x.part3.rar")!!.missing)
        assertEquals("x.rar", volumes("x.r00", "x.r00")!!.missing)
        assertEquals("x.r00", volumes("x.rar", "x.rar", "x.r01")!!.missing)
        assertEquals("x.zip", volumes("x.z01", "x.z01", "x.z02")!!.missing)
        assertEquals("x.z01", volumes("x.zip", "x.zip", "x.z02")!!.missing)
        // Nothing says that there should be more: the reader finds out.
        assertNull(volumes("x.7z.001", "x.7z.001")!!.missing)
    }

    @Test
    fun theFolderIsNamedAfterTheArchive() {
        assertEquals("a.7z", SplitNames.archiveName("a.7z.012"))
        assertEquals("a.om", SplitNames.archiveName("a.om.001"))
        assertFalse(SplitNames.isVolume("a.om4.001"))
        assertEquals("a.tar.gz", SplitNames.archiveName("a.tar.gz.001"))
        assertEquals("a.rar", SplitNames.archiveName("a.part02.rar"))
        assertEquals("a.rar", SplitNames.archiveName("a.r05"))
        assertEquals("a.zip", SplitNames.archiveName("a.z01"))
        assertTrue(SplitNames.isVolume("a.part02.rar"))
    }
}
