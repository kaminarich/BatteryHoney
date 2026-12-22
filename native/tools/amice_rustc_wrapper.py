#!/usr/bin/env python3
"""
RUSTC_WRAPPER that intercepts `bh_link` (which contains all 3 daemons' outer logic +
handshake + config reader) and `bhguard` (`libbhguard.so` JNI glue), compiles their
LLVM-20 bitcode through Amice obfuscation passes (BCF + MBA + Indirect Branch +
Indirect Call + BB Split), and replaces the object code inside the rlib / before link.

All other crates (`std`, `core`, `alloc`, `bh_hash`, `sha2`, etc.) pass through
untouched so NIST SHA-256 and `build-std` stay fast and reliable.
"""

import os
import subprocess
import sys
import tempfile
from pathlib import Path


def main():
    rustc = sys.argv[1]
    args = sys.argv[2:]

    amice_so = os.environ.get("BH_WRAPPER_AMICE_SO", "")
    if not amice_so or not Path(amice_so).is_file():
        os.execvp(rustc, [rustc] + args)

    # Identify crate name and crate type
    crate_name = ""
    is_rlib = False
    target = ""
    out_dir = ""
    extra_filename = ""
    for i, a in enumerate(args):
        if a == "--crate-name" and i + 1 < len(args):
            crate_name = args[i + 1]
        elif a == "--crate-type" and i + 1 < len(args) and args[i + 1] in ("lib", "rlib"):
            is_rlib = True
        elif a == "--target" and i + 1 < len(args):
            target = args[i + 1]
        elif a == "--out-dir" and i + 1 < len(args):
            out_dir = args[i + 1]
        elif a.startswith("extra-filename="):
            extra_filename = a.split("=", 1)[1]

    # Only intercept our outer daemon logic crate `bh_link` (compiled as rlib)
    if crate_name != "bh_link" or not is_rlib or not target or not out_dir:
        os.execvp(rustc, [rustc] + args)

    # Add llvm-bc to --emit so rustc emits BOTH normal rlib and LLVM bitcode
    mod_args = []
    saw_emit = False
    for a in args:
        if a.startswith("--emit="):
            saw_emit = True
            if "llvm-bc" not in a:
                a = a + ",llvm-bc"
        mod_args.append(a)
    if not saw_emit:
        mod_args.append("--emit=dep-info,metadata,link,llvm-bc")

    subprocess.run([rustc] + mod_args, check=True)

    out_path = Path(out_dir)
    rlib = out_path / f"lib{crate_name}{extra_filename}.rlib"
    bc = out_path / f"{crate_name}{extra_filename}.bc"
    if not rlib.is_file() or not bc.is_file():
        # Fallback if rustc emitted per-CGU .bc files
        bcs = sorted(out_path.glob(f"{crate_name}{extra_filename}*.bc"))
        if not rlib.is_file() or not bcs:
            sys.exit(0)
        bc = bcs[0]

    triple = "aarch64-linux-android" if "android" in target else "x86_64-unknown-linux-gnu"
    opt_env = os.environ.copy()
    opt_env.update({
        "AMICE_FLATTEN": "false",  # keep event loops responsive; bh-core has full CFF
        "AMICE_BOGUS_CONTROL_FLOW": "true",
        "AMICE_BOGUS_CONTROL_FLOW_PROB": "35",
        "AMICE_MBA": "true",
        "AMICE_INDIRECT_BRANCH": "true",
        "AMICE_INDIRECT_BRANCH_FLAGS": "encrypt_block_index,shuffle_table",
        "AMICE_INDIRECT_CALL": "true",
        "AMICE_SPLIT_BASIC_BLOCK": "true",
        "AMICE_SPLIT_BASIC_BLOCK_NUM": "2",
    })

    with tempfile.TemporaryDirectory() as td:
        tdp = Path(td)
        bc_obf = tdp / "obf.bc"
        obj_obf = tdp / "obf.o"

        subprocess.run([
            "opt-20",
            "--strip-debug",
            f"-load-pass-plugin={amice_so}",
            "-passes=default<O2>",
            str(bc),
            "-o", str(bc_obf),
        ], env=opt_env, check=True)

        subprocess.run([
            "llc-20",
            f"-mtriple={triple}",
            "-relocation-model=pic",
            "-function-sections",
            "-data-sections",
            "-filetype=obj",
            "-O2",
            str(bc_obf),
            "-o", str(obj_obf),
        ], check=True)
        subprocess.run([
            "llvm-objcopy-20",
            "--strip-debug",
            "--remove-section=.eh_frame",
            "--remove-section=.eh_frame_hdr",
            str(obj_obf),
        ], check=True)

        # Find the existing .rcgu.o member inside the rlib and replace it with our Amice-obfuscated .o
        members = subprocess.check_output(["llvm-ar-20", "t", str(rlib)], text=True).splitlines()
        rcgu_objs = [m for m in members if m.endswith(".rcgu.o")]
        if rcgu_objs:
            # Remove all old rcgu objects (with codegen-units=1 there is 1) and add our obfuscated one
            subprocess.run(["llvm-ar-20", "d", str(rlib)] + rcgu_objs, check=True)
            target_member = tdp / rcgu_objs[0]
            obj_obf.replace(target_member)
            subprocess.run(["llvm-ar-20", "rcs", str(rlib), str(target_member)], check=True)


if __name__ == "__main__":
    main()
