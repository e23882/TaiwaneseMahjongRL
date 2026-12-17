"""建置 Rust 環境並放到 trainer/ 底下，供 Python 匯入。"""

import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def main() -> None:
    command = ["cargo", "build", "--release", "-p", "bindings", *sys.argv[1:]]
    subprocess.run(command, cwd=ROOT, check=True)
    target = ROOT / "trainer" / "mahjong_env.pyd"
    if target.exists():
        # 訓練中的檔案不能覆蓋但可以改名；訓練重新啟動後才會用到新版
        os.replace(target, target.with_suffix(".old"))
    shutil.copyfile(ROOT / "target" / "release" / "mahjong_env.dll", target)
    print(f"已更新 {target}")


if __name__ == "__main__":
    main()
