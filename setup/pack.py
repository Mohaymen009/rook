"""pack.py <folder with rook.exe and engine> <setup program without contents> <output folder>

Makes the downloads: RookSetup-<version>.exe, Rook-<version>-portable.zip and the small
RookUpdate-<version>-<engine>-<build>.exe, which has no engine. Rook takes that one by itself when its engine can stay.
The setup program is the small program followed by its contents, packed with the compression that comes with
Windows (LZMS), then a list of the contents, the place where that list starts, and a mark.
"""
import ctypes, hashlib, json, os, struct, sys, zipfile
from concurrent.futures import ThreadPoolExecutor

LZMS, BLOCK, MARK = 5, 64 << 20, b'ROOKPACK'
cab = ctypes.WinDLL('cabinet')
here = os.path.dirname(os.path.abspath(__file__))
read = lambda p: open(p, 'rb').read()


def pack(raw):
    # Packing takes minutes, so parts that didn't change can be kept between runs.
    kept = os.environ.get('ROOK_PACK_CACHE')
    kept = kept and os.path.join(kept, hashlib.sha256(raw).hexdigest())
    if kept and os.path.exists(kept):
        return read(kept)
    h, size = ctypes.c_void_p(), ctypes.c_size_t()
    assert cab.CreateCompressor(LZMS, None, ctypes.byref(h))
    block = ctypes.c_uint32(BLOCK)
    assert cab.SetCompressorInformation(h, 1, ctypes.byref(block), 4)
    out = ctypes.create_string_buffer(len(raw) + (1 << 20))
    assert cab.Compress(h, raw, ctypes.c_size_t(len(raw)), out, ctypes.c_size_t(len(out)), ctypes.byref(size)), ctypes.GetLastError()
    cab.CloseCompressor(h)
    small = ctypes.string_at(out, size.value)
    if kept:
        os.makedirs(os.path.dirname(kept), exist_ok=True)
        with open(kept, 'wb') as f:
            f.write(small)
    return small


def main(stage, program, out):
    version = next(l.split('"')[1] for l in open(here + '/../Cargo.toml', encoding='utf8') if l.startswith('version'))
    files = []
    for d, _, names in os.walk(stage + '/engine'):
        for n in names:
            p = os.path.join(d, n)
            files.append((os.path.relpath(p, stage).replace('\\', '/'), read(p)))
    # Alike files next to each other pack better.
    files.sort(key=lambda f: (os.path.splitext(f[0])[1], f[0]))
    files.append(('rook.exe', read(stage + '/rook.exe')))
    for name, source in (('LICENSE.txt', 'LICENSE'), ('NOTICES.txt', 'NOTICES.md')):
        if os.path.exists(f'{here}/../{source}'):
            files.append((name, read(f'{here}/../{source}')))
    engine = json.loads(read(stage + '/engine/rook-engine.json'))
    setup, portable, update = f'{out}/RookSetup-{version}.exe', f'{out}/Rook-{version}-portable.zip', f'{out}/RookUpdate-{version}-{engine["version"]}-{engine["build"]}.exe'
    os.makedirs(out, exist_ok=True)
    write(setup, read(program), files, version, engine)
    write(update, read(program), [f for f in files if not f[0].startswith('engine/')], version, engine)
    with zipfile.ZipFile(portable, 'w', zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        for n, b in files:
            z.writestr('Rook/' + n, b)
        z.writestr('Rook/portable.txt', 'Rook keeps your data in the "data" folder next to this file.\r\nDelete this file before the first start to keep it in your Windows account instead.\r\n')
    for p in (setup, update, portable):
        print(os.path.basename(p), os.path.getsize(p), hashlib.sha256(read(p)).hexdigest())


def write(name, exe, files, version, engine):
    """A setup program with these files inside."""
    whole = b''.join(b for _, b in files)
    parts = [whole[i:i + BLOCK] for i in range(0, len(whole), BLOCK)]
    with ThreadPoolExecutor(4) as pool:
        packed = list(pool.map(pack, parts))
    at, blocks = len(exe), []
    for raw, small in zip(parts, packed):
        blocks.append([at, len(small), len(raw), hashlib.sha256(small).hexdigest()])
        at += len(small)
    index = json.dumps({'version': version, 'engine': engine['version'], 'build': engine['build'], 'program': len(exe), 'files': [[n, len(b)] for n, b in files], 'blocks': blocks}).encode()
    with open(name, 'wb') as f:
        for b in (exe, *packed, index, struct.pack('<Q', at), MARK):
            f.write(b)


if __name__ == '__main__':
    main(*sys.argv[1:])
