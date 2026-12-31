import io, struct, tarfile, zlib, sys, os
def raw_zip(path, names):
    out = io.BytesIO(); cd = b''
    for n, data in names:
        off = out.tell(); crc = zlib.crc32(data)
        out.write(struct.pack('<IHHHHHIIIHH', 0x04034b50, 20, 0, 0, 0, 0x5b21, crc, len(data), len(data), len(n), 0) + n + data)
        cd += struct.pack('<IHHHHHHIIIHHHHHII', 0x02014b50, 20, 20, 0, 0, 0, 0x5b21, crc, len(data), len(data), len(n), 0, 0, 0, 0, 0, off) + n
    o = out.tell(); out.write(cd + struct.pack('<IHHHHIIH', 0x06054b50, 0, 0, len(names), len(names), len(cd), o, 0)); open(path, 'wb').write(out.getvalue())
files = [('中文文件夹/说明文档.txt', 'uno'), ('中文文件夹/使用教程.txt', 'dos'), ('安装方法.txt', 'tres')]
os.makedirs('in', exist_ok=True)
raw_zip('in/gbk.zip', [(n.encode('gbk'), d.encode()) for n, d in files])
raw_zip('in/utf8.zip', [(n.encode(), d.encode()) for n, d in files])
raw_zip('in/ru.zip', [('Документы и письма.txt'.encode('cp866'), b'uno'), ('Инструкция по установке.txt'.encode('cp866'), b'dos')])
with tarfile.open('in/gbk.tar', 'w', format=tarfile.GNU_FORMAT, encoding='gbk') as t:
    for n, d in files:
        i = tarfile.TarInfo(n); i.size = len(d); t.addfile(i, io.BytesIO(d.encode()))
