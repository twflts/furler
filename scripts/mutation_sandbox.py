#!/usr/bin/env python3
"""変異テスト用の共通サンドボックス実行ツール。

言語・変異テストのツールに依存しない。プロジェクトを複製し、複製の中だけで
任意のコマンド（変異テストのツール、または変異を入れるスクリプト）を実行する。
元のソースは変更しない。変異の生成と、テストの実行は、渡したコマンドが行う。

使い方:
    mutation_sandbox.py doctor
    mutation_sandbox.py run --project DIR [オプション] -- コマンド 引数...

安全の層:
    1. 複製: 複製の場所を検査し、複製の中だけで実行する
    2. 環境: 環境変数を許可リストで渡し、HOME と TMPDIR を複製の中へ向ける
    3. プロセス: 新しいセッションで起動し、時間切れ・中断・親の強制終了で、
       子と孫を止める
    4. ネットワーク: 既定で外部への通信を遮断し、ローカルホストだけ使えるように
       する（unshare）。任意で uid を落とす（setpriv）
    5. 検知: 実行の前後で、元のファイルの指紋と、一時領域の一覧を比べる

終了コード（コマンドの終了コードが 63 以下なら、そのまま返す）:
    0 成功 / 1〜63 コマンドの終了コード / 63 コマンドの 64 以上の終了コード、
    またはコマンドを起動できない
    64 検査で拒否した（引数・場所・シンボリックリンク） / 65 基準の実行の失敗
    70 元のファイルが変わった / 71 プロセスまたは一時ファイルが残った
    72 ネットワークを遮断できない / 73 同じ複製の場所を使用中
    74 必要な出力がない / 75 中断された / 124 時間切れ

POSIX（Linux を想定）のみ。/proc が無い環境では、環境変数の印による残った
プロセスの検出を行わない（プロセスグループの停止のみ）。
"""

from __future__ import annotations

import argparse
import contextlib
import dataclasses
import fcntl
import fnmatch
import hashlib
import json
import os
import re
import resource
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from collections.abc import Callable, Iterator
from pathlib import Path
from typing import IO

MARKER_NAME = ".mutation-sandbox"
MARKER_TEXT = "mutation-sandbox v1\n"
TAG_ENV = "MUTSBX_TAG"
SANDBOX_ENV = "MUTSBX_SANDBOX"
WORK_DIRS = ("src", "home", "tmp")

EXIT_REFUSED = 64
EXIT_BASELINE = 65
EXIT_CHANGED = 70
EXIT_LEFTOVER = 71
EXIT_NO_NETNS = 72
EXIT_LOCKED = 73
EXIT_NO_OUTPUT = 74
EXIT_INTERRUPTED = 75
EXIT_TIMEOUT = 124
EXIT_CHILD_HIGH = 63
EXIT_NOT_RUNNABLE = 63

# 新しいネットワークの名前空間では、lo が無効になる。有効にしてから、コマンドを
# 実行する（テストが、ローカルホストのサーバーを使うため）。ifreq は 40 バイト。
LOOPBACK_SNIPPET = (
    "import fcntl, os, socket, struct, sys\n"
    "s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)\n"
    "r = fcntl.ioctl(s, 0x8913, struct.pack('16sH22x', b'lo', 0))\n"
    "flags = struct.unpack('16sH22x', r)[1]\n"
    "fcntl.ioctl(s, 0x8914, struct.pack('16sH22x', b'lo', flags | 1))\n"
    "try:\n"
    "    os.execvp(sys.argv[1], sys.argv[1:])\n"
    "except OSError as e:\n"
    "    print('コマンドを起動できない:', e, file=sys.stderr)\n"
    "    sys.exit(127)\n"
)
NET_MODES = ("loopback", "none", "on")

DEFAULT_ENV_NAMES = (
    "PATH", "LANG", "LANGUAGE", "LC_ALL", "LC_CTYPE", "TERM", "TZ",
)
SECRET_NAME = re.compile(
    r"TOKEN|SECRET|PASSW|CREDENTIAL|API_?KEY|PRIVATE|^AWS_|^SSH_AUTH_SOCK"
    r"|^GITHUB_|^GH_|^GOOGLE_|^AZURE_|^ANTHROPIC_|^OPENAI_",
    re.IGNORECASE,
)
DEFAULT_EXCLUDES = (".git",)
DEFAULT_META_ONLY = (".git",)


class RefusedError(Exception):
    """検査で拒否した。メッセージを表示して、終了コード 64 で終える。"""


class NetworkUnavailableError(Exception):
    """ネットワークの遮断を求めたが、この環境では動かない。"""


class LockedError(Exception):
    """同じ複製の場所を、別のプロセスが使っている。"""


@dataclasses.dataclass(frozen=True)
class Config:
    """run の設定。

    Attributes:
        project: 元のプロジェクトのディレクトリ（解決済み）。
        sandbox: 複製の場所（解決済み）。
        command: 複製の中で実行するコマンド。
        baseline: 変異なしで先に実行するコマンド。なければ空。
        excludes: 複製と指紋から除くパターン。
        protect: 指紋を取る追加のパス（内容のハッシュ）。
        protect_meta: 指紋を取る追加のパス（大きさと更新時刻のみ）。
        env_names: 親の環境から渡す環境変数の名前。
        env_set: 子に設定する環境変数。
        collect: 複製の中から、結果として持ち帰る相対パス。
        timeout: コマンドの時間切れ（秒）。
        grace: 中断・時間切れのとき、TERM から KILL までの待ち（秒）。
        mem_mb: データ領域の上限（MiB）。None なら掛けない。
        net: ネットワークの扱い。loopback・none・on のいずれか。
        drop_uid: 落とす先の uid。None なら落とさない。
        keep: 終了後も複製を残すか。
        require_output: 出力に含まれるべき正規表現。なければ空。
        leak_check: 一時領域と HOME の一覧を比べるか。
    """

    project: Path
    sandbox: Path
    command: list[str]
    baseline: list[str]
    excludes: tuple[str, ...]
    protect: tuple[Path, ...]
    protect_meta: tuple[Path, ...]
    env_names: tuple[str, ...]
    env_set: dict[str, str]
    collect: tuple[str, ...]
    timeout: float
    grace: float
    mem_mb: int | None
    net: str
    drop_uid: int | None
    keep: bool
    require_output: str
    leak_check: bool


def log(message: str) -> None:
    """標準エラー出力に、ツールのメッセージを書く。"""
    print(f"mutation-sandbox: {message}", file=sys.stderr, flush=True)


def is_within(child: Path, parent: Path) -> bool:
    """子のパスが、親と同じか、親の下にあるかを返す。"""
    return child == parent or parent in child.parents


def read_mount_points() -> list[Path]:
    """/proc/mounts から、ルート以外のマウントの場所を読む。

    Returns:
        マウントの場所の一覧。/proc/mounts がなければ空。
    """
    points: list[Path] = []
    try:
        text = Path("/proc/mounts").read_text(encoding="utf-8")
    except OSError:
        return points
    for line in text.splitlines():
        fields = line.split()
        if len(fields) < 2:
            continue
        point = Path(fields[1].replace("\\040", " "))
        if point != Path("/"):
            points.append(point)
    return points


def validate_paths(
    project: Path,
    sandbox: Path,
    protect: list[Path],
    mounts: list[Path],
) -> None:
    """複製の場所が、安全かを検査する。

    Args:
        project: 解決済みの元のプロジェクト。
        sandbox: 解決済みの複製の場所。
        protect: 解決済みの保護する追加のパス。
        mounts: ルート以外のマウントの場所。

    Raises:
        RefusedError: 複製の場所が、次のいずれかの場合。ルート、浅すぎる場所、
            プロジェクトの中・同じ・祖先、HOME・作業ディレクトリ・本ツールの
            置き場所・保護するパス・マウントの場所の祖先（または同じ）、
            ディレクトリでない、印のない空でないディレクトリ。
    """
    if len(sandbox.parts) < 3:
        raise RefusedError(f"複製の場所が浅すぎる: {sandbox}")
    if is_within(sandbox, project) or is_within(project, sandbox):
        raise RefusedError(
            f"複製の場所とプロジェクトが、重なっている: {sandbox}"
        )
    guarded = [
        Path.home().resolve(),
        Path.cwd().resolve(),
        Path(__file__).resolve().parent,
        *protect,
        *mounts,
    ]
    for path in guarded:
        if is_within(path, sandbox):
            raise RefusedError(
                f"複製の場所が、守る場所を含んでいる: {sandbox} ⊇ {path}"
            )
    if sandbox.exists():
        if not sandbox.is_dir():
            raise RefusedError(f"複製の場所がディレクトリでない: {sandbox}")
        marker = sandbox / MARKER_NAME
        non_empty = any(sandbox.iterdir())
        if non_empty and not (
            marker.is_file() and marker.read_text() == MARKER_TEXT
        ):
            raise RefusedError(
                f"印（{MARKER_NAME}）のない空でない場所は使えない: {sandbox}"
            )


def default_sandbox(project: Path) -> Path:
    """プロジェクトごとの、既定の複製の場所を返す。

    Args:
        project: 解決済みの元のプロジェクト。

    Returns:
        一時領域の下の、利用者ごとのディレクトリの中の場所。
    """
    digest = hashlib.sha256(str(project).encode()).hexdigest()[:8]
    base = Path(tempfile.gettempdir()) / f"mutation-sandbox-{os.getuid()}"
    return (base / f"{project.name}-{digest}").resolve()


def is_excluded(rel: str, name: str, patterns: tuple[str, ...]) -> bool:
    """相対パスまたは名前が、除外のパターンに一致するかを返す。"""
    return any(
        fnmatch.fnmatch(rel, p) or fnmatch.fnmatch(name, p) for p in patterns
    )


def walk_entries(
    root: Path, excludes: tuple[str, ...]
) -> Iterator[tuple[str, Path, str]]:
    """除外を除いて、root の下の要素を、順に返す。除外した場所には入らない。

    Args:
        root: 走査するディレクトリ。
        excludes: 除外のパターン。

    Yields:
        （root からの相対パス, 絶対パス, 種類）。種類は dir・file・link。
    """
    for current, dirs, files in os.walk(root, followlinks=False):
        rel_dir = Path(current).relative_to(root)
        kept = []
        for name in sorted(dirs):
            rel = str(rel_dir / name)
            full = Path(current) / name
            if is_excluded(rel, name, excludes):
                continue
            if full.is_symlink():
                yield rel, full, "link"
                continue
            kept.append(name)
            yield rel, full, "dir"
        dirs[:] = kept
        for name in sorted(files):
            rel = str(rel_dir / name)
            full = Path(current) / name
            if is_excluded(rel, name, excludes):
                continue
            yield rel, full, "link" if full.is_symlink() else "file"


def find_symlinks(root: Path, excludes: tuple[str, ...]) -> list[str]:
    """除外を除いて、root の下のシンボリックリンクを探す。

    複製がリンクを通って元のファイルを書き換えないよう、リンクがあれば中止する。
    """
    return [
        rel for rel, _full, kind in walk_entries(root, excludes)
        if kind == "link"
    ]


def hash_file(path: Path) -> str:
    """ファイルの内容の SHA-256 を返す。読めなければ、その旨の印を返す。"""
    digest = hashlib.sha256()
    try:
        with path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1 << 20), b""):
                digest.update(chunk)
    except OSError as error:
        return f"unreadable:{error.errno}"
    return digest.hexdigest()


def entry_fingerprint(full: Path, kind: str, meta_only: bool) -> str:
    """1 つの要素の指紋を返す。

    Args:
        full: 要素の絶対パス。
        kind: dir・file・link。
        meta_only: 内容でなく、大きさと更新時刻のみを使うか。
    """
    if kind == "dir":
        return "dir"
    if kind == "link":
        return f"link:{os.readlink(full)}"
    try:
        stat = full.stat()
    except OSError as error:
        return f"unreadable:{error.errno}"
    if meta_only:
        return f"{stat.st_mode:o}:{stat.st_size}:{stat.st_mtime_ns}"
    return f"{stat.st_mode:o}:{hash_file(full)}"


def fingerprint(
    roots: list[tuple[Path, tuple[str, ...], bool]],
) -> dict[str, str]:
    """ファイルの指紋を取る。

    Args:
        roots: （場所, 除外のパターン, 内容でなく大きさと更新時刻のみか）の列。
            場所がファイルなら、そのファイルだけを対象にする。

    Returns:
        絶対パスから、指紋への対応。存在しない場所は absent とする。
    """
    result: dict[str, str] = {}
    for root, excludes, meta_only in roots:
        if not root.exists() and not root.is_symlink():
            result[str(root)] = "absent"
        elif root.is_file() and not root.is_symlink():
            result[str(root)] = entry_fingerprint(root, "file", meta_only)
        else:
            result[str(root)] = "dir"
            for _rel, full, kind in walk_entries(root, excludes):
                result[str(full)] = entry_fingerprint(full, kind, meta_only)
    return result


def diff_fingerprints(
    before: dict[str, str], after: dict[str, str]
) -> list[str]:
    """2 つの指紋の差（追加・削除・変更）を、パスの一覧で返す。"""
    changed = [p for p in before if after.get(p) != before[p]]
    changed += [p for p in after if p not in before]
    return sorted(changed)


def build_env(cfg: Config, tag: str) -> dict[str, str]:
    """子プロセスに渡す環境変数を作る。

    許可リストの変数だけを親から渡し、HOME と TMPDIR 系を複製の中へ向ける。

    Args:
        cfg: run の設定。
        tag: 残ったプロセスを見つける印。

    Returns:
        子の環境変数。
    """
    home = cfg.sandbox / "home"
    tmp = cfg.sandbox / "tmp"
    env = {n: os.environ[n] for n in cfg.env_names if n in os.environ}
    env.update(
        {
            "HOME": str(home),
            "TMPDIR": str(tmp),
            "TEMP": str(tmp),
            "TMP": str(tmp),
            "XDG_CACHE_HOME": str(home / ".cache"),
            "XDG_CONFIG_HOME": str(home / ".config"),
            "XDG_DATA_HOME": str(home / ".local" / "share"),
            "XDG_STATE_HOME": str(home / ".local" / "state"),
            SANDBOX_ENV: str(cfg.sandbox),
            TAG_ENV: tag,
        }
    )
    env.update(cfg.env_set)
    return env


def probe_command(prefix: list[str]) -> bool:
    """接頭のコマンドが、実際に動くかを、true を実行して確かめる。"""
    try:
        done = subprocess.run(
            [*prefix, "true"],
            capture_output=True,
            timeout=10,
            check=False,
        )
    except (OSError, subprocess.SubprocessError):
        return False
    return done.returncode == 0


def isolation_prefix(cfg: Config) -> list[str]:
    """ネットワークの遮断と uid の降格のための、コマンドの接頭を作る。

    Args:
        cfg: run の設定。

    Returns:
        接頭のコマンド。何も要らなければ空。

    Raises:
        RefusedError: 遮断・降格を求めたが、この環境で動かない場合。
    """
    prefix: list[str] = []
    if cfg.drop_uid is not None:
        uid = str(cfg.drop_uid)
        prefix += [
            "setpriv", f"--reuid={uid}", f"--regid={uid}",
            "--clear-groups", "--no-new-privs",
        ]
        if not probe_command(prefix):
            raise RefusedError("uid を落とせない（setpriv が動かない）")
    if cfg.net != "on":
        net = ["unshare", "-Urn", "--"]
        if cfg.net == "loopback":
            net += [sys.executable, "-I", "-c", LOOPBACK_SNIPPET]
        if not probe_command([*prefix, *net]):
            raise NetworkUnavailableError(
                "ネットワークを遮断できない（unshare が動かない）。"
                "--net on で、遮断なしの実行を明示できる"
            )
        prefix += net
    return prefix


@contextlib.contextmanager
def sandbox_lock(sandbox: Path) -> Iterator[None]:
    """複製の場所のロックを取る。同じ場所の同時の実行を、拒否する。

    Raises:
        LockedError: すでに別のプロセスが、ロックを持っている。
    """
    lock_path = sandbox.parent / f"{sandbox.name}.lock"
    # 711: 降格した uid が、複製の場所へ辿れるように、実行の権限だけを与える
    lock_path.parent.mkdir(parents=True, exist_ok=True, mode=0o711)
    fd = os.open(lock_path, os.O_CREAT | os.O_RDWR, 0o600)
    try:
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError as error:
            raise LockedError(str(sandbox)) from error
        yield
    finally:
        os.close(fd)


def remove_tree(path: Path, sandbox: Path) -> None:
    """複製の中の作業ディレクトリを、安全に削除する。

    sandbox の直下の作業ディレクトリ以外は、削除しない。
    読み取り専用にされたファイルは、書き込みを許可して再試行する。

    Raises:
        RefusedError: path が、sandbox の直下の作業ディレクトリでない。
    """
    if path.parent != sandbox or path.name not in WORK_DIRS:
        raise RefusedError(f"削除の対象が、作業ディレクトリでない: {path}")
    if not path.exists() and not path.is_symlink():
        return

    def retry(
        func: Callable[[str], object], target: str, _exc: BaseException
    ) -> None:
        """削除の失敗の後に、権限を直して再試行する。"""
        with contextlib.suppress(OSError):
            os.chmod(Path(target).parent, 0o700)
            os.chmod(target, 0o700)
        func(target)

    if path.is_symlink():
        path.unlink()
    else:
        shutil.rmtree(path, onexc=retry)


def clean_workdirs(sandbox: Path) -> None:
    """複製の場所の作業ディレクトリ（src・home・tmp）を、削除する。"""
    for name in WORK_DIRS:
        remove_tree(sandbox / name, sandbox)


def prepare_sandbox(cfg: Config) -> None:
    """複製の場所を準備し、プロジェクトを src に複製する。

    前回の作業ディレクトリと結果を消し、印を書く。

    Raises:
        RefusedError: プロジェクトに、シンボリックリンクがある。
    """
    links = find_symlinks(cfg.project, cfg.excludes)
    if links:
        raise RefusedError(
            f"プロジェクトにシンボリックリンクがある（{len(links)} 個）。"
            "変異の対象と関係がなければ、--exclude で除く"
            f"（例: --exclude '{links[0]}'）。対象なら、実体にする: "
            f"{links[:5]}"
        )
    cfg.sandbox.mkdir(parents=True, exist_ok=True, mode=0o700)
    (cfg.sandbox / MARKER_NAME).write_text(MARKER_TEXT)
    clean_workdirs(cfg.sandbox)
    out = cfg.sandbox / "out"
    if out.exists():
        shutil.rmtree(out)
    out.mkdir(mode=0o700)
    for name in ("home", "tmp"):
        (cfg.sandbox / name).mkdir(mode=0o700)
    shutil.copytree(
        cfg.project,
        cfg.sandbox / "src",
        symlinks=True,
        ignore=lambda d, names: [
            n
            for n in names
            if is_excluded(
                str((Path(d) / n).relative_to(cfg.project)), n, cfg.excludes
            )
        ],
    )
    if cfg.drop_uid is not None:
        for path in (cfg.sandbox, *cfg.sandbox.rglob("*")):
            os.chown(path, cfg.drop_uid, cfg.drop_uid, follow_symlinks=False)


def tagged_processes(tag: str, sandbox: Path) -> list[int]:
    """印の環境変数を持つ、または作業ディレクトリが複製の中のプロセスを探す。

    プロセスの引数ではなく、環境変数と作業ディレクトリを見る。引数には、
    複製の場所が入らないことがあり、見逃すため。

    Args:
        tag: 子の環境変数 MUTSBX_TAG の値。
        sandbox: 複製の場所。

    Returns:
        プロセス ID の一覧（自分自身を除く）。/proc がなければ空。
    """
    found: list[int] = []
    proc = Path("/proc")
    if not proc.is_dir():
        return found
    needle = f"{TAG_ENV}={tag}".encode()
    for entry in proc.iterdir():
        if not entry.name.isdigit() or int(entry.name) == os.getpid():
            continue
        try:
            environ = (entry / "environ").read_bytes().split(b"\0")
            hit = needle in environ
            if not hit:
                hit = is_within(Path(os.readlink(entry / "cwd")), sandbox)
        except OSError:
            continue
        if hit and not is_zombie(int(entry.name)):
            found.append(int(entry.name))
    return found


def is_zombie(pid: int) -> bool:
    """プロセスが、終了して待たれていない状態（zombie）かを返す。"""
    try:
        stat = Path(f"/proc/{pid}/stat").read_text()
    except OSError:
        return True
    return stat.rsplit(")", 1)[-1].split()[0] == "Z"


def kill_tagged(tag: str, sandbox: Path, sweeps: int = 3) -> int:
    """印のあるプロセスを、KILL で止める。新しく作られるものも見るため繰り返す。

    Returns:
        止めようとしたプロセスの総数。
    """
    total = 0
    for _ in range(sweeps):
        pids = tagged_processes(tag, sandbox)
        if not pids:
            break
        total += len(pids)
        for pid in pids:
            with contextlib.suppress(OSError):
                os.kill(pid, signal.SIGKILL)
        time.sleep(0.2)
    return total


def watchdog(parent_pid: int, tag: str, sandbox: Path) -> int:
    """親が強制終了された場合に、子孫を止め、作業ディレクトリを消す。

    親の終了を、0.5 秒ごとに確かめる。親が正常に終了するときは、親が
    本プロセスを止める。

    Returns:
        終了コード（0）。
    """
    os.chdir("/")
    while not is_zombie(parent_pid):
        time.sleep(0.5)
    kill_tagged(tag, sandbox, sweeps=5)
    with contextlib.suppress(OSError, RefusedError):
        clean_workdirs(sandbox)
    return 0


def start_watchdog(tag: str, sandbox: Path) -> subprocess.Popen[bytes] | None:
    """親の強制終了を見張るプロセスを、別のセッションで起動する。

    Returns:
        起動したプロセス。/proc がなければ None。
    """
    if not Path("/proc").is_dir():
        return None
    return subprocess.Popen(
        [
            sys.executable, "-I", str(Path(__file__).resolve()),
            "_watchdog", str(os.getpid()), tag, str(sandbox),
        ],
        start_new_session=True,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        env={"PATH": os.environ.get("PATH", "/usr/bin:/bin")},
    )


@dataclasses.dataclass
class RunResult:
    """1 回のコマンドの実行結果。

    Attributes:
        returncode: コマンドの終了コード。時間切れ・中断のときは None。
        timed_out: 時間切れで止めたか。
        interrupted: シグナルで中断したか。
        log_text: 出力（標準出力と標準エラー出力を、合わせたもの）。
    """

    returncode: int | None
    timed_out: bool
    interrupted: bool
    log_text: str


class Interrupt:
    """SIGINT・SIGTERM・SIGHUP を受けたことを、記録する。"""

    def __init__(self) -> None:
        """記録を空にして、シグナルの処理を登録する。"""
        self.signum: int | None = None
        self._old: dict[int, object] = {}
        for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP):
            self._old[sig] = signal.signal(sig, self._handle)

    def _handle(self, signum: int, _frame: object) -> None:
        """受けたシグナルを記録する。"""
        self.signum = signum

    def restore(self) -> None:
        """シグナルの処理を、元に戻す。"""
        for sig, handler in self._old.items():
            signal.signal(sig, handler)  # type: ignore[arg-type]


def limits(mem_mb: int | None) -> Callable[[], None]:
    """子プロセスの資源の上限を設定する関数を返す。

    Args:
        mem_mb: データ領域の上限（MiB）。None なら掛けない。

    Returns:
        preexec_fn に渡す関数。コアダンプは、常に出さない。
    """

    def apply() -> None:
        """子プロセスで、資源の上限を設定する。"""
        resource.setrlimit(resource.RLIMIT_CORE, (0, 0))
        if mem_mb is not None:
            size = mem_mb * 1024 * 1024
            resource.setrlimit(resource.RLIMIT_DATA, (size, size))

    return apply


def tee(stream: IO[bytes], sink: list[str], log_path: Path) -> None:
    """子の出力を、標準出力・ログファイル・メモリに書き写す。"""
    with log_path.open("a", encoding="utf-8", errors="replace") as handle:
        for raw in iter(stream.readline, b""):
            text = raw.decode("utf-8", errors="replace")
            sink.append(text)
            handle.write(text)
            handle.flush()
            sys.stdout.write(text)
            sys.stdout.flush()


def stop_group(proc: subprocess.Popen[bytes], grace: float) -> None:
    """プロセスグループに TERM を送り、待ってから KILL を送る。

    終了した直接の子は、待って回収する（回収しないと、グループが空にならない）。
    """
    pgid = proc.pid
    with contextlib.suppress(OSError):
        os.killpg(pgid, signal.SIGTERM)
    deadline = time.monotonic() + grace
    while time.monotonic() < deadline:
        proc.poll()
        try:
            os.killpg(pgid, 0)
        except OSError:
            return
        time.sleep(0.1)
    with contextlib.suppress(OSError):
        os.killpg(pgid, signal.SIGKILL)


def run_in_sandbox(
    cfg: Config,
    command: list[str],
    tag: str,
    prefix: list[str],
    interrupt: Interrupt,
    log_path: Path,
) -> RunResult:
    """複製の中で、コマンドを実行し、終了・時間切れ・中断を処理する。

    Args:
        cfg: run の設定。
        command: 実行するコマンド。
        tag: 残ったプロセスを見つける印。
        prefix: ネットワークの遮断・uid の降格の接頭。
        interrupt: シグナルの記録。
        log_path: 出力を追記するログファイル。

    Returns:
        実行結果。
    """
    if interrupt.signum is not None:
        return RunResult(None, False, True, "")
    try:
        proc = subprocess.Popen(
            [*prefix, *command],
            cwd=cfg.sandbox / "src",
            env=build_env(cfg, tag),
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            start_new_session=True,
            preexec_fn=limits(cfg.mem_mb),
        )
    except OSError as error:
        log(f"コマンドを起動できない: {error}")
        return RunResult(EXIT_NOT_RUNNABLE, False, False, "")
    chunks: list[str] = []
    reader = threading.Thread(
        target=tee, args=(proc.stdout, chunks, log_path), daemon=True
    )
    reader.start()
    deadline = time.monotonic() + cfg.timeout
    timed_out = False
    while proc.poll() is None:
        if interrupt.signum is not None:
            stop_group(proc, cfg.grace)
            break
        if time.monotonic() > deadline:
            timed_out = True
            stop_group(proc, cfg.grace)
            break
        time.sleep(0.05)
    returncode = proc.wait()
    reader.join(timeout=2)
    interrupted = interrupt.signum is not None
    return RunResult(
        None if (timed_out or interrupted) else returncode,
        timed_out,
        interrupted,
        "".join(chunks),
    )


def first_component_under(root: Path, path: Path) -> set[str]:
    """パスが root の下にあるとき、root 直下の名前の集合を返す。"""
    if path == root or not is_within(path, root):
        return set()
    return {path.relative_to(root).parts[0]}


def top_level_names(directory: Path) -> set[str] | None:
    """ディレクトリ直下の名前の集合を返す。読めなければ None。"""
    try:
        return {p.name for p in directory.iterdir()}
    except OSError:
        return None


def collect_results(cfg: Config) -> list[str]:
    """複製の中の結果を、out/collected に持ち帰る。

    Returns:
        持ち帰れなかった相対パスの一覧。
    """
    missing: list[str] = []
    src = (cfg.sandbox / "src").resolve()
    dest = cfg.sandbox / "out" / "collected"
    for rel in cfg.collect:
        source = (src / rel).resolve()
        if not is_within(source, src) or not source.exists():
            missing.append(rel)
            continue
        target = dest / rel
        target.parent.mkdir(parents=True, exist_ok=True)
        if source.is_dir():
            shutil.copytree(source, target, symlinks=True)
        else:
            shutil.copy2(source, target)
    return missing


def child_exit(code: int) -> int:
    """コマンドの終了コードを、ツールの終了コードの範囲に直す。"""
    return code if code <= EXIT_CHILD_HIGH else EXIT_CHILD_HIGH


def execute(cfg: Config) -> int:
    """サンドボックスでの実行の本体。複製・実行・検査・後始末を行い、終了コードを返す。

    Args:
        cfg: run の設定。

    Returns:
        ツールの終了コード。
    """
    started = time.monotonic()
    tag = uuid.uuid4().hex
    tmp_root = Path(tempfile.gettempdir())
    home = Path.home()
    own_names = first_component_under(tmp_root, cfg.sandbox)
    lock_name = f"{cfg.sandbox.name}.lock"
    tmp_before = top_level_names(tmp_root)
    home_before = top_level_names(home)
    roots = [
        (cfg.project, cfg.excludes, False),
        *[(p, (), False) for p in cfg.protect],
        *[(p, (), True) for p in cfg.protect_meta],
        *[
            (cfg.project / m, (), True)
            for m in DEFAULT_META_ONLY
            if (cfg.project / m).exists()
        ],
    ]
    report: dict[str, object] = {
        "project": str(cfg.project),
        "sandbox": str(cfg.sandbox),
        "command": cfg.command,
        "network_isolated": cfg.net != "on",
        "network_mode": cfg.net,
    }
    with sandbox_lock(cfg.sandbox):
        interrupt = Interrupt()
        dog: subprocess.Popen[bytes] | None = None
        code = 0
        try:
            prepare_sandbox(cfg)
            prefix = isolation_prefix(cfg)
            before = fingerprint(roots)
            dog = start_watchdog(tag, cfg.sandbox)
            log_path = cfg.sandbox / "out" / "run.log"
            if cfg.baseline:
                base = run_in_sandbox(
                    cfg, cfg.baseline, tag, prefix, interrupt, log_path
                )
                report["baseline_exit"] = base.returncode
                if base.returncode != 0:
                    log("変異なしの実行が失敗した。変異テストを中止する")
                    code = EXIT_BASELINE
            if code == 0:
                result = run_in_sandbox(
                    cfg, cfg.command, tag, prefix, interrupt, log_path
                )
                report["exit_code"] = result.returncode
                report["timed_out"] = result.timed_out
                report["interrupted"] = result.interrupted
                code = judge_result(cfg, result)
            leftover = kill_tagged(tag, cfg.sandbox)
            report["leftover_processes"] = leftover
            if leftover:
                log(f"残ったプロセスを {leftover} 個止めた")
                code = EXIT_LEFTOVER if code in (0, EXIT_TIMEOUT) else code
            missing = collect_results(cfg)
            if missing:
                log(f"持ち帰れなかったパス: {missing}")
            changed = diff_fingerprints(before, fingerprint(roots))
            report["changed_files"] = changed[:50]
            if changed:
                log(f"元のファイルが変わった（{len(changed)} 件）: "
                    f"{changed[:5]}")
                code = EXIT_CHANGED
            if cfg.leak_check:
                leaks = leaked_names(
                    tmp_before, top_level_names(tmp_root),
                    own_names | {lock_name},
                ) + leaked_names(home_before, top_level_names(home), set())
                report["leaked_names"] = leaks
                if leaks:
                    log(f"一時領域または HOME に残ったもの: {leaks[:5]}")
                    code = EXIT_LEFTOVER if code == 0 else code
        except RefusedError as error:
            log(f"拒否: {error}")
            code = EXIT_REFUSED
        except NetworkUnavailableError as error:
            log(f"拒否: {error}")
            code = EXIT_NO_NETNS
        finally:
            if dog is not None:
                dog.kill()
                dog.wait()
            interrupt.restore()
            kill_tagged(tag, cfg.sandbox, sweeps=1)
            finish(cfg, report, code, time.monotonic() - started)
    return code


def judge_result(cfg: Config, result: RunResult) -> int:
    """コマンドの結果から、終了コードを決める。

    Args:
        cfg: run の設定。
        result: コマンドの実行結果。

    Returns:
        ツールの終了コード。
    """
    if result.interrupted:
        return EXIT_INTERRUPTED
    if result.timed_out:
        return EXIT_TIMEOUT
    assert result.returncode is not None
    code = child_exit(result.returncode)
    if cfg.require_output and not re.search(
        cfg.require_output, result.log_text, re.MULTILINE
    ):
        log(f"出力に、必要なパターンがない: {cfg.require_output}")
        return EXIT_NO_OUTPUT if code == 0 else code
    return code


def leaked_names(
    before: set[str] | None, after: set[str] | None, allowed: set[str]
) -> list[str]:
    """実行の前後で、新しくできた名前（許可したものを除く）を返す。"""
    if before is None or after is None:
        return []
    return sorted(after - before - allowed)


def finish(
    cfg: Config, report: dict[str, object], code: int, seconds: float
) -> None:
    """報告を書き、作業ディレクトリを後始末する。

    Args:
        cfg: run の設定。
        report: 報告の内容（更新して書き出す）。
        code: ツールの終了コード。
        seconds: 所要時間（秒）。
    """
    report["tool_exit_code"] = code
    report["seconds"] = round(seconds, 1)
    out = cfg.sandbox / "out"
    if out.is_dir():
        (out / "report.json").write_text(
            json.dumps(report, ensure_ascii=False, indent=2) + "\n"
        )
        log(f"報告: {out / 'report.json'}（結果の持ち帰り: {out}）")
    if not cfg.keep:
        for name in WORK_DIRS:
            with contextlib.suppress(OSError, RefusedError):
                remove_tree(cfg.sandbox / name, cfg.sandbox)


def parse_env_set(items: list[str]) -> dict[str, str]:
    """KEY=VALUE の一覧を、辞書にする。

    Raises:
        RefusedError: 形式が不正、または機密らしい名前。
    """
    result: dict[str, str] = {}
    for item in items:
        key, sep, value = item.partition("=")
        if not sep or not key:
            raise RefusedError(f"--env-set は KEY=VALUE の形式: {item}")
        result[key] = value
    return result


def build_parser() -> argparse.ArgumentParser:
    """コマンドラインの引数の定義を作る。"""
    parser = argparse.ArgumentParser(
        description="変異テスト用の共通サンドボックス実行ツール"
    )
    sub = parser.add_subparsers(dest="action", required=True)
    sub.add_parser("doctor", help="この環境で使える機能を表示する")
    sub.add_parser("_watchdog").add_argument("rest", nargs="*")
    run = sub.add_parser("run", help="複製の中でコマンドを実行する")
    run.add_argument("--project", required=True, help="元のプロジェクト")
    run.add_argument("--sandbox", help="複製の場所（既定: 一時領域の下）")
    run.add_argument("--exclude", action="append", default=[],
                     help="複製と指紋から除くパターン（既定: .git）")
    run.add_argument("--protect", action="append", default=[],
                     help="指紋を取る追加のパス（内容）")
    run.add_argument("--protect-meta", action="append", default=[],
                     help="指紋を取る追加のパス（大きさと更新時刻）")
    run.add_argument("--env", action="append", default=[],
                     help="親から渡す環境変数の名前")
    run.add_argument("--env-set", action="append", default=[],
                     help="子に設定する KEY=VALUE")
    run.add_argument("--allow-secret-env", action="store_true",
                     help="機密らしい名前の環境変数を渡すことを許す")
    run.add_argument("--collect", action="append", default=[],
                     help="複製の中から持ち帰る相対パス")
    run.add_argument("--baseline", default="",
                     help="変異なしで先に実行するコマンド（1 つの文字列）")
    run.add_argument("--require-output", default="",
                     help="出力に含まれるべき正規表現")
    run.add_argument("--timeout", type=float, default=3600.0)
    run.add_argument("--grace", type=float, default=30.0)
    run.add_argument("--mem-mb", type=int, default=None)
    run.add_argument(
        "--net", choices=NET_MODES, default="loopback",
        help="loopback: 外部へは出られず、ローカルホストは使える（既定）。"
             "none: ローカルホストも使えない。on: 遮断しない")
    run.add_argument("--drop-uid", type=int, default=None)
    run.add_argument("--keep", action="store_true")
    run.add_argument("--no-leak-check", action="store_true")
    run.add_argument("command", nargs=argparse.REMAINDER)
    return parser


def make_config(args: argparse.Namespace) -> Config:
    """引数から設定を作り、プロジェクトと複製の場所を検査する。

    Raises:
        RefusedError: 引数・場所が不正。
    """
    project = Path(args.project).resolve()
    if not project.is_dir():
        raise RefusedError(f"プロジェクトがディレクトリでない: {project}")
    command = args.command[1:] if args.command[:1] == ["--"] else args.command
    if not command:
        raise RefusedError("実行するコマンドがない（-- の後に書く）")
    sandbox = (
        Path(args.sandbox).resolve() if args.sandbox
        else default_sandbox(project)
    )
    protect = [Path(p).resolve() for p in args.protect]
    protect_meta = [Path(p).resolve() for p in args.protect_meta]
    for path in (*protect, *protect_meta):
        if not path.exists():
            raise RefusedError(f"保護するパスが存在しない: {path}")
    validate_paths(project, sandbox, [*protect, *protect_meta],
                   read_mount_points())
    env_names = tuple(DEFAULT_ENV_NAMES) + tuple(args.env)
    env_set = parse_env_set(args.env_set)
    if not args.allow_secret_env:
        bad = [n for n in (*args.env, *env_set) if SECRET_NAME.search(n)]
        if bad:
            raise RefusedError(
                f"機密らしい名前の環境変数は渡せない: {bad}"
                "（--allow-secret-env で許す）"
            )
    if args.drop_uid is not None and os.getuid() != 0:
        raise RefusedError("--drop-uid は root で実行する")
    return Config(
        project=project,
        sandbox=sandbox,
        command=command,
        baseline=shlex.split(args.baseline),
        excludes=tuple(args.exclude) or DEFAULT_EXCLUDES,
        protect=tuple(protect),
        protect_meta=tuple(protect_meta),
        env_names=env_names,
        env_set=env_set,
        collect=tuple(args.collect),
        timeout=args.timeout,
        grace=args.grace,
        mem_mb=args.mem_mb,
        net=args.net,
        drop_uid=args.drop_uid,
        keep=args.keep,
        require_output=args.require_output,
        leak_check=not args.no_leak_check,
    )


def doctor() -> int:
    """この環境で使える安全の機能を表示する。

    Returns:
        終了コード（0）。
    """
    checks = {
        "proc（残ったプロセスの検出）": Path("/proc").is_dir(),
        "unshare -Urn（ネットワークの遮断）":
            probe_command(["unshare", "-Urn", "--"]),
        "setpriv（uid の降格。root のみ）":
            os.getuid() == 0 and probe_command(["setpriv", "--reuid=61000"]),
    }
    for name, ok in checks.items():
        print(f"{'あり' if ok else 'なし'}: {name}")
    return 0


def main(argv: list[str] | None = None) -> int:
    """エントリポイント。

    Args:
        argv: 引数。None なら sys.argv を使う。

    Returns:
        終了コード。
    """
    if os.name != "posix":
        log("POSIX 以外では動かない")
        return EXIT_REFUSED
    args = build_parser().parse_args(argv)
    if args.action == "doctor":
        return doctor()
    if args.action == "_watchdog":
        pid, tag, sandbox = args.rest
        return watchdog(int(pid), tag, Path(sandbox))
    try:
        cfg = make_config(args)
    except RefusedError as error:
        log(f"拒否: {error}")
        return EXIT_REFUSED
    try:
        return execute(cfg)
    except LockedError:
        log(f"同じ複製の場所を、別のプロセスが使っている: {cfg.sandbox}")
        return EXIT_LOCKED


if __name__ == "__main__":
    sys.exit(main())
