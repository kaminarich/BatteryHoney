#!/usr/bin/env python3
"""
Builds hardened native Rust artifacts for Battery Honey:
  1. Compiles `bh-core` (no_std) to LLVM 20 bitcode (`rustc +1.89.0 --emit=llvm-bc`).
  2. Transforms bitcode with pinned Amice v0.1.6-beta.2 LLVM-20 plugin (CFF, BCF, MBA,
     Indirect Branches w/ encrypted shuffled tables, Indirect Calls, BB Split).
  3. Compiles obfuscated bitcode to PIC ELF object (`llc-20`) -> `libbh_core_obf.a`.
  4. Compiles the 3 daemons (`batteryhoney-bin`, `autocut-bin`, `bypass-bin`) and
     `libbhguard.so` linking `libbh_core_obf.a`, scrubbing build paths & symbols.
  5. Strips `.comment` and build-id notes, seals executable PT_LOAD (PF_X) SHA-256
     into `BH_SEAL_SLOT`, and encrypts ARM64 daemon payloads into `assets/bin/*`.
"""

import argparse
import hashlib
import hmac
import os
import shutil
import struct
import subprocess
import sys
import urllib.request
from pathlib import Path

AMICE_TAG = "v0.1.6-beta.2"
AMICE_ASSET = "libamice-llvm20-linux-x86_64.so"
AMICE_URL = f"https://github.com/fuqiuluo/amice/releases/download/{AMICE_TAG}/{AMICE_ASSET}"
AMICE_SHA256 = "23865a10c364a225739691284484f04c4ad5ab5d0e0a6ecdd1d13568a08ac930"

RUST_TOOLCHAIN = os.environ.get("BH_RUST_TOOLCHAIN", "1.89.0")
PINNED_CERT_SHA256 = bytes.fromhex("054042c4c08331dcc69b623b47308a2e23846597448e0e1a9c7aac9211d68a65")
ASSET_PEPPER = bytes.fromhex("95d697b147679114ece99db2dd6ea69cf6bfbb9a7df598ca9852d896a9399f2d")
SEAL_MASK = bytes.fromhex("eac6a568a6a99db3dde79f3d4dc9bc4ecb6f923a918f73ee8a485d5a96223dce")
SEAL_MARKER = bytes([0xB7, 0x4E, 0x91, 0x2C, 0x63, 0xA8, 0x55, 0xDF])

DAEMONS = [
    ("batteryhoney-bin", 1),
    ("autocut-bin", 2),
    ("bypass-bin", 3),
]


def run(cmd, cwd=None, env=None):
    print(f"+ {' '.join(str(x) for x in cmd)}", flush=True)
    subprocess.run(cmd, cwd=cwd, env=env, check=True)


def sha256_file(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(65536), b""):
            h.update(chunk)
    return h.hexdigest()


def ensure_amice_plugin(cache_dir: Path) -> Path:
    explicit = os.environ.get("AMICE_PLUGIN_PATH")
    if explicit and Path(explicit).is_file():
        p = Path(explicit)
        if sha256_file(p) != AMICE_SHA256:
            raise RuntimeError(f"AMICE_PLUGIN_PATH SHA-256 mismatch: {p}")
        return p

    cache_dir.mkdir(parents=True, exist_ok=True)
    dst = cache_dir / AMICE_ASSET
    if dst.is_file() and sha256_file(dst) == AMICE_SHA256:
        return dst

    print(f"Downloading pinned Amice LLVM-20 plugin ({AMICE_TAG})...", flush=True)
    tmp = dst.with_suffix(".tmp")
    urllib.request.urlretrieve(AMICE_URL, tmp)
    got = sha256_file(tmp)
    if got != AMICE_SHA256:
        tmp.unlink(missing_ok=True)
        raise RuntimeError(f"Amice plugin SHA-256 mismatch: expected {AMICE_SHA256}, got {got}")
    tmp.replace(dst)
    dst.chmod(0o755)
    return dst


def find_ndk_clang() -> str:
    explicit = os.environ.get("CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER")
    if explicit and Path(explicit).is_file():
        return explicit
    candidates = []
    for var in ("ANDROID_NDK_HOME", "ANDROID_NDK_ROOT"):
        v = os.environ.get(var)
        if v:
            candidates.append(Path(v))
    sdk = Path(os.environ.get("ANDROID_HOME") or os.environ.get("ANDROID_SDK_ROOT") or "/opt/android-sdk")
    ndk_dir = sdk / "ndk"
    if ndk_dir.is_dir():
        candidates.extend(sorted(ndk_dir.iterdir(), reverse=True))
    for ndk in candidates:
        for host in ("linux-x86_64", "darwin-x86_64", "darwin-arm64"):
            p = ndk / "toolchains" / "llvm" / "prebuilt" / host / "bin" / "aarch64-linux-android26-clang"
            if p.is_file():
                return str(p)
    raise RuntimeError("Could not locate Android NDK aarch64-linux-android26-clang")


def build_remap_flags(repo_root: Path) -> list[str]:
    flags = [
        f"--remap-path-prefix={repo_root}=/w",
        f"--remap-path-prefix={Path.home()}=/h",
        "--remap-path-prefix=/home/runner=/h",
        "--remap-path-prefix=/opt/cargo=/c",
        "--remap-path-prefix=/root/.cargo=/c",
        "--remap-path-prefix=batteryhoney-bin/src/main.rs=a",
        "--remap-path-prefix=autocut-bin/src/main.rs=b",
        "--remap-path-prefix=bypass-bin/src/main.rs=c",
        "--remap-path-prefix=bh-link/src/lib.rs=d",
        "--remap-path-prefix=bh-guard/src/lib.rs=e",
        "--remap-path-prefix=bh-core/src=f",
        "--remap-path-prefix=bh-hash/src/lib.rs=h",
    ]
    cargo_home = os.environ.get("CARGO_HOME")
    if cargo_home:
        flags.append(f"--remap-path-prefix={cargo_home}=/c")
    # Also remap rustc sysroot source prefix
    try:
        sysroot = subprocess.check_output(
            ["rustc", f"+{RUST_TOOLCHAIN}", "--print", "sysroot"], text=True
        ).strip()
        flags.append(f"--remap-path-prefix={sysroot}=/s")
        ver = subprocess.check_output(["rustc", f"+{RUST_TOOLCHAIN}", "-vV"], text=True)
        for line in ver.splitlines():
            if line.startswith("commit-hash:"):
                ch = line.split(":", 1)[1].strip()
                flags.append(f"--remap-path-prefix=/rustc/{ch}=/s")
    except Exception:
        pass
    return flags


def seal_elf_text(elf_path: Path) -> str:
    data = bytearray(elf_path.read_bytes())
    if data[:6] != b"\x7fELF\x02\x01":
        raise RuntimeError(f"Not an ELF64 LE binary: {elf_path}")
    e_phoff = struct.unpack_from("<Q", data, 32)[0]
    e_phentsize = struct.unpack_from("<H", data, 54)[0]
    e_phnum = struct.unpack_from("<H", data, 56)[0]

    h = hashlib.sha256()
    hashed = False
    for idx in range(e_phnum):
        off = e_phoff + idx * e_phentsize
        p_type, p_flags, p_offset, _vaddr, _paddr, p_filesz = struct.unpack_from("<IIQQQQ", data, off)
        if p_type == 1 and (p_flags & 1) != 0 and p_filesz > 0:
            h.update(data[p_offset : p_offset + p_filesz])
            hashed = True
    if not hashed:
        raise RuntimeError(f"No executable PT_LOAD segment found in {elf_path}")

    digest = h.digest()
    masked = bytes(a ^ b for a, b in zip(digest, SEAL_MASK))
    pos = data.find(SEAL_MARKER)
    if pos < 0 or pos + 40 > len(data):
        raise RuntimeError(f"BH_SEAL_SLOT marker not found in {elf_path}")
    data[pos + 8 : pos + 40] = masked
    elf_path.write_bytes(data)
    return digest.hex()


def encrypt_asset(plain: bytes, bin_id: int) -> bytes:
    header = bytes([0x48, 0xB3, 0x19, 0xE2])
    nonce = os.urandom(16)
    pt_len = struct.pack("<I", len(plain))
    enc_key = hmac.new(ASSET_PEPPER, PINNED_CERT_SHA256 + bytes([bin_id]) + nonce, hashlib.sha256).digest()

    ct = bytearray(len(plain))
    offset = 0
    ctr = 0
    while offset < len(plain):
        ks = hashlib.sha256(enc_key + nonce + struct.pack("<I", ctr)).digest()
        take = min(32, len(plain) - offset)
        for i in range(take):
            ct[offset + i] = plain[offset + i] ^ ks[i]
        offset += take
        ctr += 1

    body = header + nonce + pt_len + bytes(ct)
    tag = hmac.new(enc_key, body, hashlib.sha256).digest()
    return body + tag


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--target", default="aarch64-linux-android")
    ap.add_argument("--assets-out", type=Path, default=None)
    ap.add_argument("--jnilibs-out", type=Path, default=None)
    ap.add_argument("--sealed-out", type=Path, default=None)
    ap.add_argument("--test-harness", action="store_true")
    ap.add_argument("--no-amice", action="store_true", help="Baseline build without Amice LLVM passes (for A/B size/perf benchmarking)")
    args = ap.parse_args()

    script_dir = Path(__file__).resolve().parent
    native_dir = script_dir.parent
    repo_root = native_dir.parent
    core_dir = native_dir / "bh-core"

    is_android = "android" in args.target
    ndk_clang = find_ndk_clang() if is_android else None

    cache_dir = Path(os.environ.get("AMICE_CACHE_DIR") or (native_dir / "target" / "amice-cache"))
    amice_so = None if args.no_amice else ensure_amice_plugin(cache_dir)

    work_dir = native_dir / "target" / f"obf-{args.target}{'-test' if args.test_harness else ''}{'-plain' if args.no_amice else ''}"
    work_dir.mkdir(parents=True, exist_ok=True)

    remap_flags = build_remap_flags(repo_root)

    # Step 1: Compile bh-core -> LLVM 20 bitcode
    core_env = os.environ.copy()
    core_env["CARGO_INCREMENTAL"] = "0"
    if ndk_clang:
        core_env["CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"] = ndk_clang
    core_env["RUSTFLAGS"] = " ".join(remap_flags + ["-C", "debuginfo=0", "-C", "relocation-model=pic", "-D", "warnings"])

    core_target_dir = work_dir / "core-cargo"
    core_cmd = [
        "cargo", f"+{RUST_TOOLCHAIN}", "rustc",
        "--release",
        "--target", args.target,
        "--target-dir", str(core_target_dir),
        "--lib",
    ]
    if args.test_harness:
        core_cmd.extend(["--features", "test_harness"])
    core_cmd.extend(["--", "--emit=llvm-bc"])
    run(core_cmd, cwd=core_dir, env=core_env)

    bc_files = sorted((core_target_dir / args.target / "release" / "deps").glob("bh_core-*.bc"), key=lambda p: p.stat().st_mtime, reverse=True)
    if not bc_files:
        raise RuntimeError("bh_core LLVM bitcode (.bc) not produced")
    bc_in = bc_files[0]

    # Step 2: Run Amice LLVM-20 obfuscation passes via opt-20
    bc_out = work_dir / "bh_core_obf.bc"
    if amice_so is not None:
        opt_env = os.environ.copy()
        opt_env.update({
            "AMICE_FLATTEN": "true",
            "AMICE_BOGUS_CONTROL_FLOW": "true",
            "AMICE_BOGUS_CONTROL_FLOW_PROB": "75",
            "AMICE_MBA": "true",
            "AMICE_INDIRECT_BRANCH": "true",
            "AMICE_INDIRECT_BRANCH_FLAGS": "encrypt_block_index,shuffle_table",
            "AMICE_INDIRECT_CALL": "true",
            "AMICE_SPLIT_BASIC_BLOCK": "true",
            "AMICE_SPLIT_BASIC_BLOCK_NUM": "2",
        })
        run([
            "opt-20",
            "--strip-debug",
            f"-load-pass-plugin={amice_so}",
            "-passes=default<O2>",
            str(bc_in),
            "-o", str(bc_out),
        ], env=opt_env)
    else:
        run(["opt-20", "--strip-debug", "-passes=default<O2>", str(bc_in), "-o", str(bc_out)])

    # Step 3: Compile obfuscated bitcode to PIC ELF object + static archive
    obj_out = work_dir / "bh_core_obf.o"
    triple = "aarch64-linux-android" if is_android else "x86_64-unknown-linux-gnu"
    run([
        "llc-20",
        f"-mtriple={triple}",
        "-relocation-model=pic",
        "-filetype=obj",
        "-O2",
        str(bc_out),
        "-o", str(obj_out),
    ])
    # Strip any residual debug sections and weaken/localize panic handler if present
    run(["llvm-objcopy-20", "--strip-debug", str(obj_out)])
    lib_out = work_dir / "libbh_core_obf.a"
    lib_out.unlink(missing_ok=True)
    run(["llvm-ar-20", "rcs", str(lib_out), str(obj_out)])

    # Step 4: Build daemons (+ libbhguard.so for Android) linking libbh_core_obf.a
    ws_target_dir = work_dir / "ws-cargo"
    ws_env = os.environ.copy()
    ws_env["CARGO_INCREMENTAL"] = "0"
    ws_env["BH_CORE_LIB_DIR"] = str(work_dir)
    if ndk_clang:
        ws_env["CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER"] = ndk_clang
    ws_flags = remap_flags + [
        "-C", "debuginfo=0",
        "-C", "link-arg=-Wl,--build-id=none",
        "-C", "link-arg=-Wl,--gc-sections",
        "-C", "link-arg=-s",
        "-D", "warnings",
    ]
    ws_env["RUSTFLAGS"] = " ".join(ws_flags)

    bin_cmd = [
        "cargo", f"+{RUST_TOOLCHAIN}", "build",
        "--release",
        "--target", args.target,
        "--target-dir", str(ws_target_dir),
        "-p", "batteryhoney-bin",
        "-p", "autocut-bin",
        "-p", "bypass-bin",
    ]
    if args.test_harness:
        bin_cmd.extend([
            "--features",
            "batteryhoney-bin/test_harness,autocut-bin/test_harness,bypass-bin/test_harness",
        ])
    run(bin_cmd, cwd=native_dir, env=ws_env)

    # Build libbhguard.so for Android with symbol export version script
    guard_so_src = None
    if is_android:
        guard_env = ws_env.copy()
        exports_map = native_dir / "bh-guard" / "exports.map"
        guard_env["RUSTFLAGS"] = " ".join(ws_flags + [f"-C", f"link-arg=-Wl,--version-script={exports_map}"])
        run([
            "cargo", f"+{RUST_TOOLCHAIN}", "build",
            "--release",
            "--target", args.target,
            "--target-dir", str(ws_target_dir),
            "-p", "bh-guard",
        ], cwd=native_dir, env=guard_env)
        guard_so_src = ws_target_dir / args.target / "release" / "libbhguard.so"

    # Step 5: Strip .comment/.note sections, seal PF_X .text SHA-256, and package
    rel_dir = ws_target_dir / args.target / "release"
    sealed_dir = args.sealed_out or (work_dir / "sealed")
    sealed_dir.mkdir(parents=True, exist_ok=True)

    assets_bin_dir = (args.assets_out / "bin") if args.assets_out else None
    if assets_bin_dir:
        assets_bin_dir.mkdir(parents=True, exist_ok=True)

    for name, bin_id in DAEMONS:
        src = rel_dir / name
        dst_sealed = sealed_dir / name
        shutil.copy2(src, dst_sealed)
        run([
            "llvm-strip-20",
            "--strip-all",
            "--remove-section=.comment",
            "--remove-section=.note.gnu.build-id",
            "--remove-section=.note.ABI-tag",
            str(dst_sealed),
        ])
        text_hash = seal_elf_text(dst_sealed)
        dst_sealed.chmod(0o755)
        print(f"Sealed {name} ({dst_sealed.stat().st_size} B) PF_X sha256={text_hash[:16]}...", flush=True)

        if assets_bin_dir:
            enc = encrypt_asset(dst_sealed.read_bytes(), bin_id)
            out_asset = assets_bin_dir / name
            out_asset.write_bytes(enc)
            print(f"Packed encrypted asset {out_asset} ({len(enc)} B)", flush=True)

    if guard_so_src and args.jnilibs_out:
        abi_dir = args.jnilibs_out / "arm64-v8a"
        abi_dir.mkdir(parents=True, exist_ok=True)
        dst_so = abi_dir / "libbhguard.so"
        shutil.copy2(guard_so_src, dst_so)
        run([
            "llvm-strip-20",
            "--strip-unneeded",
            "--remove-section=.comment",
            "--remove-section=.note.gnu.build-id",
            "--remove-section=.note.ABI-tag",
            str(dst_so),
        ])
        print(f"Staged {dst_so} ({dst_so.stat().st_size} B)", flush=True)

    print("NATIVE_HARDENED_BUILD_OK", flush=True)


if __name__ == "__main__":
    main()
