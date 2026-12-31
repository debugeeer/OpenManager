/*
 * Copyright (c) 2026 OpenManager
 * All Rights Reserved.
 */

package me.zhanghai.android.files.provider.archive

import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.channels.Channels
import java.nio.channels.WritableByteChannel
import java.util.Random
import java.util.zip.CRC32
import java.util.zip.ZipEntry
import java.util.zip.ZipFile
import java.util.zip.ZipOutputStream
import java8.nio.channels.SeekableByteChannel
import me.zhanghai.android.files.provider.archive.archiver.ArchiveFormat
import me.zhanghai.android.files.provider.archive.archiver.ArchiveReader
import me.zhanghai.android.files.provider.archive.archiver.CompressionLevels
import me.zhanghai.android.files.provider.archive.archiver.ReadArchive
import me.zhanghai.android.files.provider.archive.archiver.SplitNames
import me.zhanghai.android.files.provider.archive.archiver.SplitVolumes
import me.zhanghai.android.files.provider.archive.archiver.SplitWriteChannel
import me.zhanghai.android.files.provider.archive.archiver.VolumeSizes
import me.zhanghai.android.files.provider.archive.archiver.WriteArchive
import me.zhanghai.android.files.provider.common.PosixFileMode
import me.zhanghai.android.files.provider.common.PosixFileType
import me.zhanghai.android.files.util.asFileName
import me.zhanghai.android.libarchive.Archive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/**
 * The formats of "Create archive" and its volumes.
 *
 * The compressors are in libarchive, whose library is only built for Android: the tests that go
 * through it (roundTrip…) are skipped where it cannot be loaded, as on the JVM of the CI. The
 * others always run.
 */
class ArchiveExtraFormatsAndSplitTest {
    @get:Rule
    val folder = TemporaryFolder()

    private class ReadChannel(private val bytes: ByteArray) : SeekableByteChannel {
        private var position = 0L

        override fun read(dst: ByteBuffer): Int {
            if (position >= bytes.size) return -1
            val count = minOf(dst.remaining(), bytes.size - position.toInt(), 700)
            dst.put(bytes, position.toInt(), count)
            position += count
            return count
        }

        override fun write(src: ByteBuffer): Int = throw UnsupportedOperationException()
        override fun position(): Long = position
        override fun position(newPosition: Long): SeekableByteChannel = apply { position = newPosition }
        override fun size(): Long = bytes.size.toLong()
        override fun truncate(size: Long): SeekableByteChannel = throw UnsupportedOperationException()
        override fun isOpen(): Boolean = true
        override fun close() {}
    }

    /** Volumes in memory. Each takes 700 bytes at most at once, as a slow storage may do. */
    private class Volumes(size: Long) {
        val parts = mutableListOf<ByteArrayOutputStream>()
        var openCount = 0

        val channel = SplitWriteChannel(size) { number ->
            assertEquals("volumes are made in order", parts.size, number)
            assertEquals("the volume before is closed", 0, openCount)
            val out = ByteArrayOutputStream()
            parts += out
            ++openCount
            object : WritableByteChannel {
                private var isOpen = true

                override fun write(src: ByteBuffer): Int {
                    val bytes = ByteArray(minOf(src.remaining(), 700))
                    src.get(bytes)
                    out.write(bytes)
                    return bytes.size
                }

                override fun isOpen(): Boolean = isOpen

                override fun close() {
                    if (isOpen) --openCount
                    isOpen = false
                }
            }
        }

        fun joined(): SeekableByteChannel = SplitVolumes.join(parts.map { ReadChannel(it.toByteArray()) }, false)
    }

    private fun readAll(channel: SeekableByteChannel): ByteArray =
        SplitVolumes.ChannelInputStream(channel).use { it.readBytes() }

    private fun randomBytes(size: Int, seed: Long = 1): ByteArray = ByteArray(size).also { Random(seed).nextBytes(it) }

    // The formats

    @Test
    fun everyFormatHasItsLibarchiveCodes() {
        val tar = Archive.FORMAT_TAR
        val raw = Archive.FORMAT_RAW
        val expected = mapOf(
            "zip" to (Archive.FORMAT_ZIP to Archive.FILTER_NONE),
            "7z" to (Archive.FORMAT_7ZIP to Archive.FILTER_NONE),
            "om" to (Archive.FORMAT_7ZIP to Archive.FILTER_NONE),
            "tar" to (tar to Archive.FILTER_NONE),
            "tar.gz" to (tar to Archive.FILTER_GZIP),
            "tar.xz" to (tar to Archive.FILTER_XZ),
            "tar.zst" to (tar to Archive.FILTER_ZSTD),
            "tar.bz2" to (tar to Archive.FILTER_BZIP2),
            "tar.lz4" to (tar to Archive.FILTER_LZ4),
            "gz" to (raw to Archive.FILTER_GZIP),
            "xz" to (raw to Archive.FILTER_XZ),
            "zst" to (raw to Archive.FILTER_ZSTD),
            "bz2" to (raw to Archive.FILTER_BZIP2),
            "lz4" to (raw to Archive.FILTER_LZ4)
        )
        assertEquals(expected, ArchiveFormat.entries.associate { it.extension to (it.format to it.filter) })
        for (format in ArchiveFormat.entries) {
            assertEquals(format.name, format.format == raw, format.isSingleFile)
        }
        assertEquals(listOf(ArchiveFormat.ZIP), ArchiveFormat.entries.filter { it.isPasswordSupported })
        assertEquals(
            listOf(ArchiveFormat.ZIP, ArchiveFormat.SEVEN_Z, ArchiveFormat.OM),
            ArchiveFormat.entries.filter { it.isSplitSupported }
        )
    }

    @Test
    fun everyLevelIsOneThatItsCompressorTakes() {
        val ranges = mapOf(
            "zip" to 1..9, "7zip" to 1..9, "gzip" to 0..9, "bzip2" to 1..9, "xz" to 0..9, "lz4" to 1..9, "zstd" to 1..22
        )
        val modules = mapOf(
            Archive.FILTER_GZIP to "gzip", Archive.FILTER_BZIP2 to "bzip2", Archive.FILTER_XZ to "xz",
            Archive.FILTER_LZ4 to "lz4", Archive.FILTER_ZSTD to "zstd"
        )
        val ram = 8L shl 30
        for (format in ArchiveFormat.entries) {
            var last = Int.MIN_VALUE
            for (choice in 0 until CompressionLevels.COUNT) {
                val level = CompressionLevels.libarchiveLevel(choice, format.format, format.filter, ram)
                val options = CompressionLevels.options(format.format, format.filter, level)
                if (level == CompressionLevels.LIBARCHIVE_DEFAULT) {
                    assertTrue("$format $choice", options.isEmpty())
                    continue
                }
                assertTrue("$format gets slower", level >= last)
                last = level
                for (option in options.filter { it.key == "compression-level" }) {
                    assertTrue("$format $choice ${option.value}", option.value.toInt() in ranges.getValue(option.module))
                }
                if (format.filter != Archive.FILTER_NONE) {
                    val option = options.single()
                    assertTrue(option.filter)
                    assertEquals(modules[format.filter], option.module)
                    assertEquals(level.toString(), option.value)
                }
            }
            // Normal is always what libarchive does by itself.
            assertEquals(
                CompressionLevels.LIBARCHIVE_DEFAULT,
                CompressionLevels.libarchiveLevel(CompressionLevels.NORMAL, format.format, format.filter, ram)
            )
        }
        assertFalse(ArchiveFormat.TAR.hasLevel)
        assertTrue(CompressionLevels.options(Archive.FORMAT_TAR, Archive.FILTER_NONE, 9).isEmpty())
    }

    @Test
    fun theFileOfASingleFileCompressorTakesTheNameOfTheArchive() {
        assertEquals("a.txt", ArchiveFormat.singleFileName("a.txt.gz"))
        assertEquals("a.txt", ArchiveFormat.singleFileName("a.txt.XZ"))
        assertEquals("a", ArchiveFormat.singleFileName("a.zst"))
        assertEquals("a b.bin", ArchiveFormat.singleFileName("a b.bin.bz2"))
        assertEquals("a.iso", ArchiveFormat.singleFileName("a.iso.lz4"))
        for (name in listOf("a.zip", "a.7z", "a.om", "a.tar", "a.tar.gz", "a.TAR.xz", "a.tgz", ".gz", "..xz", "...zst", "gz")) {
            assertNull(name, ArchiveFormat.singleFileName(name))
        }

        fun entry(name: String, type: PosixFileType = PosixFileType.REGULAR_FILE) = ReadArchive.Entry(
            name, false, null, null, null, type, 0, null, null, PosixFileMode.FILE_DEFAULT, null
        )
        assertEquals("a.txt", ArchiveReader.singleFileName("a.txt.xz", listOf(entry("data"))))
        // A .gz may say what its file is called.
        assertNull(ArchiveReader.singleFileName("a.txt.gz", listOf(entry("b.txt"))))
        assertNull(ArchiveReader.singleFileName("a.tar.xz", listOf(entry("data"))))
        assertNull(ArchiveReader.singleFileName("a.xz", listOf(entry("data"), entry("b"))))
        assertNull(ArchiveReader.singleFileName("a.xz", listOf(entry("data", PosixFileType.DIRECTORY))))
        assertNull(ArchiveReader.singleFileName(null, listOf(entry("data"))))
    }

    @Test
    fun extractingToAFolderDropsBothExtensions() {
        for (format in ArchiveFormat.entries) {
            assertEquals(format.name, "a", "a.${format.extension}".asFileName().baseName)
        }
    }

    // The volumes

    @Test
    fun volumesHaveExactlyTheirSize() {
        val bytes = randomBytes(10_000)
        for (size in listOf(1, 999, 1000, 5000, 9_999, 10_000, 20_000)) {
            val volumes = Volumes(size.toLong())
            val random = Random(size.toLong())
            var at = 0
            while (at < bytes.size) {
                val count = minOf(1 + random.nextInt(3000), bytes.size - at)
                // With bytes around what is written, which must stay out.
                val buffer = ByteBuffer.wrap(ByteArray(5) + bytes.copyOfRange(at, at + count) + ByteArray(7), 5, count)
                assertEquals(count, volumes.channel.write(buffer))
                assertEquals(5 + count, buffer.position())
                assertEquals(5 + count, buffer.limit())
                at += count
            }
            assertEquals(10_000L, volumes.channel.size())
            assertEquals(10_000L, volumes.channel.position())
            volumes.channel.close()
            assertFalse(volumes.channel.isOpen())
            assertEquals(0, volumes.openCount)

            // Without an empty volume at the end when it divides evenly.
            assertEquals((10_000 + size - 1) / size, volumes.parts.size)
            assertTrue(volumes.parts.dropLast(1).all { it.size() == size })
            assertArrayEquals(bytes, readAll(volumes.joined()))
        }
    }

    @Test
    fun aVolumeIsOnlyMadeForAByte() {
        val volumes = Volumes(10)
        assertEquals(0, volumes.channel.write(ByteBuffer.allocate(0)))
        assertEquals(0, volumes.parts.size)
        volumes.channel.write(ByteBuffer.allocate(10))
        assertEquals(1, volumes.parts.size)
        volumes.channel.write(ByteBuffer.allocate(1))
        assertEquals(2, volumes.parts.size)
        volumes.channel.close()
        volumes.channel.close()
        assertThrows(IOException::class.java) { volumes.channel.write(ByteBuffer.allocate(1)) }
    }

    @Test
    fun aVolumeThatCannotBeMadeStopsTheArchive() {
        var closed = 0
        val channel = SplitWriteChannel(4) { number ->
            if (number == 2) throw IOException("full")
            object : WritableByteChannel {
                override fun write(src: ByteBuffer): Int = src.remaining().also { src.position(src.limit()) }
                override fun isOpen(): Boolean = true
                override fun close() { ++closed }
            }
        }
        val buffer = ByteBuffer.allocate(100)
        assertEquals("full", assertThrows(IOException::class.java) { channel.write(buffer) }.message)
        assertEquals(8, buffer.position())
        assertEquals(100, buffer.limit())
        channel.close()
        assertEquals(2, closed)
    }

    @Test
    fun volumesOnTheStorageAreFoundByTheReader() {
        val bytes = randomBytes(12 * 1024 + 3)
        for (archiveName in listOf("my file.7z", "my file.om", "my file.zip")) {
            val directory = folder.newFolder()
            SplitWriteChannel(1024) {
                File(directory, SplitNames.numberedName(archiveName, it)).outputStream().channel
            }.use { it.write(ByteBuffer.wrap(bytes)) }
            val names = directory.list()!!.sorted()
            assertEquals((1..13).map { "$archiveName.${it.toString().padStart(3, '0')}" }, names)
            // From any of them.
            for (name in listOf(names.first(), names[6], names.last())) {
                val volumes = SplitNames.volumes(name) { File(directory, it).isFile }!!
                assertEquals(SplitNames.Kind.NUMBERED, volumes.kind)
                assertEquals(names, volumes.names)
                assertNull(volumes.missing)
                assertEquals(archiveName, SplitNames.archiveName(name))
                val joined = SplitVolumes.join(volumes.names.map { ReadChannel(File(directory, it).readBytes()) }, false)
                assertArrayEquals(bytes, readAll(joined))
            }
            assertTrue(File(directory, names[4]).delete())
            assertEquals(names[4], SplitNames.volumes(names.first()) { File(directory, it).isFile }!!.missing)
        }
    }

    @Test
    fun volumeNamesGoOnAfter999AndOldOnesAreNoticed() {
        assertEquals("a.7z.001", SplitNames.numberedName("a.7z", 0))
        assertEquals("a.7z.999", SplitNames.numberedName("a.7z", 998))
        assertEquals("a.7z.1000", SplitNames.numberedName("a.7z", 999))
        val names = (0 until 1200).map { SplitNames.numberedName("a.7z", it) }
        val existing = names.toSet()
        assertEquals(names, SplitNames.volumes("a.7z.1100") { it in existing }!!.names)
        val last = SplitNames.numberedName("a.zip", SplitNames.MAX_VOLUMES - 1)
        assertEquals(SplitNames.MAX_VOLUMES - 1, SplitNames.parse(last)!!.number)

        for (name in listOf("a.7z.001", "a.7z.012", "a.7z.1000", "A.7Z.003")) {
            assertTrue(name, SplitNames.isNumberedVolumeOf(name, "a.7z"))
        }
        for (name in listOf("a.7z", "b.7z.001", "a.zip.001", "a.7z.txt", "a.7z.000", "a.z01")) {
            assertFalse(name, SplitNames.isNumberedVolumeOf(name, "a.7z"))
        }
    }

    @Test
    fun aSplitZipIsReadBack() {
        val files = linkedMapOf<String, ByteArray>()
        for (i in 0 until 30) files["d${i % 3}/file $i.bin"] = randomBytes(i * 211, i.toLong())
        for (size in listOf(500L, 4096L, 1L shl 20)) {
            val volumes = Volumes(size)
            ZipOutputStream(Channels.newOutputStream(volumes.channel)).use { zip ->
                for ((name, data) in files) {
                    zip.putNextEntry(ZipEntry(name))
                    zip.write(data)
                }
            }
            assertEquals(0, volumes.openCount)
            assertEquals((size < (1L shl 20)), (volumes.parts.size > 1))
            val file = folder.newFile()
            file.writeBytes(readAll(volumes.joined()))
            ZipFile(file).use { zip ->
                assertEquals(files.keys.toList(), zip.entries().toList().map { it.name })
                for ((name, data) in files) {
                    assertArrayEquals(name, data, zip.getInputStream(zip.getEntry(name)).use { it.readBytes() })
                }
            }
        }
    }

    @Test
    fun aSplit7zIsReadBack() {
        val data = randomBytes(50_000)
        val archive = stored7z("file.bin", data)
        for (size in listOf(16L, 1000L, 4096L, 50_000L)) {
            val volumes = Volumes(size)
            Channels.newOutputStream(volumes.channel).use { it.write(archive) }
            assertEquals(((archive.size + size - 1) / size).toInt(), volumes.parts.size)
            val joined = volumes.joined()
            assertEquals(archive.size.toLong(), joined.size())
            check7z(joined)
            // As the reader does: straight to the data, wherever the volumes were cut.
            joined.position(32)
            val read = ByteBuffer.allocate(data.size)
            while (read.hasRemaining()) assertTrue(joined.read(read) > 0)
            assertArrayEquals(data, read.array())
        }
    }

    /** Follows the start header to the header at the end, whose checksums must match. */
    private fun check7z(channel: SeekableByteChannel) {
        fun read(offset: Long, size: Int): ByteBuffer {
            channel.position(offset)
            val buffer = ByteBuffer.allocate(size)
            while (buffer.hasRemaining()) assertTrue("the 7z is cut", channel.read(buffer) > 0)
            buffer.flip()
            return buffer.order(ByteOrder.LITTLE_ENDIAN)
        }
        val start = read(0, 32)
        assertArrayEquals(SEVEN_Z_SIGNATURE, start.array().copyOf(6))
        assertEquals(crc(start.array().copyOfRange(12, 32)), start.getInt(8))
        val headerOffset = 32 + start.getLong(12)
        val headerSize = start.getLong(20)
        assertEquals(channel.size(), headerOffset + headerSize)
        assertEquals(crc(read(headerOffset, headerSize.toInt()).array()), start.getInt(28))
    }

    private fun crc(bytes: ByteArray): Int = CRC32().apply { update(bytes) }.value.toInt()

    /** A 7z with one file that is not compressed. */
    private fun stored7z(name: String, data: ByteArray): ByteArray {
        fun little(size: Int, fill: ByteBuffer.() -> Unit) =
            ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN).apply(fill).array()
        // Any number may be written as 0xFF and its eight bytes.
        fun number(value: Int) = byteArrayOf(-1) + little(8) { putLong(value.toLong()) }
        val names = "$name\u0000".toByteArray(Charsets.UTF_16LE)
        val header = byteArrayOf(1, 4) +
            byteArrayOf(6, 0, 1, 9) + number(data.size) + byteArrayOf(0) +
            byteArrayOf(7, 11, 1, 0, 1, 1, 0, 12) + number(data.size) +
            byteArrayOf(10, 1) + little(4) { putInt(crc(data)) } + byteArrayOf(0) +
            byteArrayOf(8, 0, 0) +
            byteArrayOf(5, 1, 17) + number(names.size + 1) + byteArrayOf(0) + names + byteArrayOf(0, 0)
        val next = little(20) { putLong(data.size.toLong()).putLong(header.size.toLong()).putInt(crc(header)) }
        return SEVEN_Z_SIGNATURE + byteArrayOf(0, 4) + little(4) { putInt(crc(next)) } + next + data + header
    }

    @Test
    fun typedVolumeSizes() {
        val mb = VolumeSizes.MB
        assertEquals(10 * mb, VolumeSizes.parse("10", mb))
        assertEquals(mb * 3 / 2, VolumeSizes.parse(" 1.5 ", mb))
        assertEquals(mb * 3 / 2, VolumeSizes.parse("1,5", mb))
        assertEquals(VolumeSizes.MIN, VolumeSizes.parse("64", VolumeSizes.KB))
        assertEquals(1024 * VolumeSizes.GB, VolumeSizes.parse("1024", VolumeSizes.GB))
        for (text in listOf("", " ", ".", "0", "-5", "abc", "1.2.3", "0.01", "1048577", "999999999999999999999", "1e999999999")) {
            assertNull(text, VolumeSizes.parse(text, mb))
        }
        assertNull(VolumeSizes.parse("63", VolumeSizes.KB))
        assertTrue(VolumeSizes.PRESETS.all { it >= VolumeSizes.MIN })
        assertEquals(VolumeSizes.PRESETS.sorted(), VolumeSizes.PRESETS)
    }

    // Through libarchive itself

    private val content = ("OpenManager \u00f1 \u5206\u5377 ".repeat(20_000)).toByteArray() + randomBytes(100_000)

    private fun assumeLibarchive() {
        val isLoaded = try {
            Archive.writeFree(Archive.writeNew())
            true
        } catch (e: LinkageError) {
            false
        }
        assumeTrue("libarchive is only built for Android", isLoaded)
    }

    private fun write(channel: SeekableByteChannel, format: ArchiveFormat, choice: Int, files: Map<String, ByteArray>) {
        val level = CompressionLevels.libarchiveLevel(choice, format.format, format.filter, 8L shl 30)
        channel.use {
            WriteArchive(channel, format.format, format.filter, null, level).use { archive ->
                for ((name, data) in files) {
                    archive.Entry(
                        name, null, null, null, PosixFileType.REGULAR_FILE, data.size.toLong(), null, null,
                        PosixFileMode.FILE_DEFAULT, null
                    ).use { archive.writeEntry(it) }
                    archive.newDataOutputStream().write(data)
                }
            }
        }
    }

    private fun read(bytes: ByteArray): Map<String, ByteArray> =
        ReadArchive(ByteArrayInputStream(bytes), emptyList()).use { archive ->
            val files = linkedMapOf<String, ByteArray>()
            while (true) {
                val entry = archive.readEntry(Charsets.UTF_8) ?: break
                files[entry.name] = archive.newDataInputStream().readBytes()
            }
            files
        }

    private fun assertFiles(message: String, expected: Map<String, ByteArray>, actual: Map<String, ByteArray>) {
        assertEquals(message, expected.keys, actual.keys)
        for ((name, data) in expected) assertArrayEquals("$message $name", data, actual[name])
    }

    @Test
    fun roundTripOfEveryFormatAtEveryLevel() {
        assumeLibarchive()
        val several = linkedMapOf("a.txt" to content, "b/empty" to ByteArray(0), "b/\u00f1.bin" to randomBytes(5_000))
        for (format in ArchiveFormat.entries) {
            for (choice in 0 until CompressionLevels.COUNT) {
                val message = "$format $choice"
                // One big volume, to have all the bytes.
                val volumes = Volumes(1L shl 30)
                write(volumes.channel, format, choice, if (format.isSingleFile) mapOf("a.txt" to content) else several)
                val bytes = volumes.parts.single().toByteArray()
                when {
                    // Its header is at the end: reading it as a stream is not possible.
                    format.format == Archive.FORMAT_7ZIP -> check7z(ReadChannel(bytes))
                    format.isSingleFile -> {
                        val data = read(bytes).values.single()
                        assertArrayEquals(message, content, data)
                    }
                    else -> assertFiles(message, several, read(bytes))
                }
            }
        }
    }

    @Test
    fun roundTripOfSplitArchives() {
        assumeLibarchive()
        val files = linkedMapOf("a.txt" to content, "b/c.bin" to randomBytes(300_000))
        for (format in ArchiveFormat.entries.filter { it.isSplitSupported }) {
            val volumes = Volumes(VolumeSizes.MIN)
            write(volumes.channel, format, CompressionLevels.NORMAL, files)
            assertTrue(volumes.parts.size > 2)
            assertTrue(volumes.parts.dropLast(1).all { it.size().toLong() == VolumeSizes.MIN })
            if (format.format == Archive.FORMAT_7ZIP) {
                check7z(volumes.joined())
            } else {
                assertFiles(format.name, files, read(readAll(volumes.joined())))
            }
        }
    }

    private companion object {
        val SEVEN_Z_SIGNATURE = byteArrayOf(0x37, 0x7A, 0xBC.toByte(), 0xAF.toByte(), 0x27, 0x1C)
    }
}
