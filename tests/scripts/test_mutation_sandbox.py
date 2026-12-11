#!/usr/bin/env python3
"""mutation_sandbox.py のテスト。標準ライブラリの unittest を使用。

実行: python3 -B -m unittest discover -s tests/scripts（または、このファイルを直接実行する）
各テストは、専用の作業ディレクトリ（一時領域の下）の中だけで動く。
元のファイル・HOME・一時領域は、作業ディレクトリの中の偽物に向ける。
テストの後に、残ったプロセスと作業ディレクトリがないことを確かめる。
"""

import contextlib
import json
import os
import shutil
import signal
import socket
import subprocess
import sys
import tempfile
import time
import unittest
import unittest.mock
from pathlib import Path

SCRIPTS = Path(__file__).resolve().parent.parent.parent / "scripts"
sys.path.insert(0, str(SCRIPTS))
import mutation_sandbox as sbx

TOOL = SCRIPTS / "mutation_sandbox.py"
HAS_NETNS = sbx.probe_command(["unshare", "-Urn", "--"])
CAN_DROP = os.getuid() == 0 and sbx.probe_command(["setpriv", "--reuid=61000"])


def alive(pid: int) -> bool:
    """プロセスが、動いているか（zombie でないか）を返す。"""
    try:
        os.kill(pid, 0)
    except OSError:
        return False
    return not sbx.is_zombie(pid)


def wait_until(condition, seconds: float = 10.0) -> bool:  # type: ignore
    """条件が真になるまで、最大 seconds 秒、待つ。"""
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        if condition():
            return True
        time.sleep(0.05)
    return bool(condition())


class SandboxTestCase(unittest.TestCase):
    """作業ディレクトリと、ツールの実行の補助を持つ基底クラス。"""

    def setUp(self) -> None:
        """作業ディレクトリと、偽の HOME・一時領域・プロジェクトを作る。"""
        self.root = Path(tempfile.mkdtemp(prefix="mutsbx-test-")).resolve()
        self.home = self.root / "home"
        self.tmp = self.root / "tmp"
        self.work = self.root / "work"
        self.proj = self.root / "proj"
        for path in (self.home, self.tmp, self.work, self.proj):
            path.mkdir()
        (self.proj / "a.txt").write_text("original\n")
        (self.proj / "sub").mkdir()
        (self.proj / "sub" / "b.txt").write_text("bbb\n")
        self.sandbox = self.root / "sbx"
        self.procs: list[subprocess.Popen[str]] = []

    def tearDown(self) -> None:
        """残りがないことを確かめてから、作業ディレクトリを削除する。"""
        for proc in self.procs:
            if proc.poll() is None:
                proc.kill()
            proc.wait()
        wait_until(
            lambda: not sbx.tagged_processes("no-such-tag", self.root), 3)
        stray = sbx.tagged_processes("no-such-tag", self.root)
        for pid in stray:
            os.kill(pid, signal.SIGKILL)
        shutil.rmtree(self.root, ignore_errors=True)
        self.assertEqual([], stray, "テストの後に、プロセスが残った")

    def env(self, **extra: str) -> dict[str, str]:
        """ツールを起動する環境変数（HOME・TMPDIR は、偽物）を作る。"""
        base = {
            "PATH": os.environ["PATH"],
            "HOME": str(self.home),
            "TMPDIR": str(self.tmp),
        }
        base.update(extra)
        return base

    def args(self, *extra: str, sandbox: bool = True) -> list[str]:
        """run の引数を作る。--project と --sandbox を含める。"""
        args = [sys.executable, "-B", str(TOOL), "run",
                "--project", str(self.proj)]
        if sandbox:
            args += ["--sandbox", str(self.sandbox)]
        return [*args, *extra]

    def run_tool(
        self,
        *extra: str,
        timeout: float = 60,
        parent_env: dict[str, str] | None = None,
        sandbox: bool = True,
        **child_env: str,
    ) -> subprocess.CompletedProcess[str]:
        """ツールを実行し、結果を返す。引数の最後に、-- とコマンドを書く。

        child_env は、--env-set でコマンドに渡す。parent_env は、ツールを
        起動する環境変数に足す（コマンドには、許可リストを通ったものだけが渡る）。
        """
        flags = [f"--env-set={k}={v}" for k, v in child_env.items()]
        return subprocess.run(
            self.args(*flags, *extra, sandbox=sandbox),
            cwd=self.work,
            env=self.env(**(parent_env or {})),
            capture_output=True,
            text=True,
            timeout=timeout,
            check=False,
        )

    def start_tool(
        self, *extra: str, **child_env: str
    ) -> subprocess.Popen[str]:
        """ツールを、待たずに起動する。child_env は、コマンドに渡す。"""
        flags = [f"--env-set={k}={v}" for k, v in child_env.items()]
        proc = subprocess.Popen(
            self.args(*flags, *extra),
            cwd=self.work,
            env=self.env(),
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
        )
        self.procs.append(proc)
        return proc

    def snapshot(self, path: Path) -> dict[str, str]:
        """ディレクトリの指紋を取る（テストの期待値の独立した確認用）。"""
        return {
            str(p.relative_to(path)): p.read_text()
            for p in sorted(path.rglob("*"))
            if p.is_file()
        }

    def report(self) -> dict[str, object]:
        """複製の場所の out/report.json を読む。"""
        data: dict[str, object] = json.loads(
            (self.sandbox / "out" / "report.json").read_text()
        )
        return data


class TestNormalRun(SandboxTestCase):
    """正常な実行: 複製の中でだけ動き、元は変わらない。"""

    def test_command_runs_in_copy_and_project_is_unchanged(self) -> None:
        """コマンドは複製を書き換え、元のプロジェクトは変わらない。"""
        before = self.snapshot(self.proj)
        done = self.run_tool(
            "--collect", "a.txt", "--",
            "sh", "-c", "echo mutated > a.txt; pwd; cat a.txt",
        )
        self.assertEqual(0, done.returncode, done.stderr)
        self.assertIn(str(self.sandbox / "src"), done.stdout)
        self.assertEqual(before, self.snapshot(self.proj))
        collected = self.sandbox / "out" / "collected" / "a.txt"
        self.assertEqual("mutated\n", collected.read_text())
        self.assertFalse((self.sandbox / "src").exists())
        self.assertEqual(0, self.report()["tool_exit_code"])

    def test_child_exit_code_is_returned(self) -> None:
        """コマンドの終了コードが、そのまま返る。64 以上は 63 になる。"""
        self.assertEqual(3, self.run_tool("--", "sh", "-c", "exit 3")
                         .returncode)
        self.assertEqual(63, self.run_tool("--", "sh", "-c", "exit 70")
                         .returncode)

    def test_env_is_allowlisted_and_redirected(self) -> None:
        """機密の環境変数は渡らず、HOME と TMPDIR は複製の中を向く。"""
        done = self.run_tool(
            "--env", "KEEP_ME", "--", "sh", "-c", "env",
            parent_env={
                "FAKE_TOKEN": "t", "AWS_ACCESS_KEY_ID": "k",
                "KEEP_ME": "yes", "SSH_AUTH_SOCK": "/x", "OTHER_VAR": "o",
            },
        )
        lines = done.stdout.splitlines()
        self.assertIn("KEEP_ME=yes", lines)
        self.assertIn(f"HOME={self.sandbox}/home", lines)
        self.assertIn(f"TMPDIR={self.sandbox}/tmp", lines)
        for name in ("FAKE_TOKEN", "AWS_ACCESS_KEY_ID", "SSH_AUTH_SOCK",
                     "OTHER_VAR"):
            self.assertFalse(any(x.startswith(name + "=") for x in lines),
                             name)

    def test_exclude_pattern_is_not_copied(self) -> None:
        """--exclude に一致するものは、複製に入らない。"""
        (self.proj / "target").mkdir()
        (self.proj / "target" / "big.bin").write_text("x")
        done = self.run_tool("--exclude", "target", "--exclude", ".git",
                             "--", "ls")
        self.assertIn("a.txt", done.stdout.split())
        self.assertNotIn("target", done.stdout.split())

    def test_stale_marked_sandbox_is_cleaned(self) -> None:
        """印のある前回の複製は、実行の前に消される。"""
        (self.sandbox / "src").mkdir(parents=True)
        (self.sandbox / "src" / "old.txt").write_text("old")
        (self.sandbox / sbx.MARKER_NAME).write_text(sbx.MARKER_TEXT)
        done = self.run_tool("--", "ls")
        self.assertEqual(0, done.returncode, done.stderr)
        self.assertNotIn("old.txt", done.stdout)

    def test_require_output(self) -> None:
        """必要な出力がなければ 74、あれば 0 を返す。"""
        ng = self.run_tool("--require-output", r"mutants: [1-9]", "--",
                           "echo", "mutants: 0")
        ok = self.run_tool("--require-output", r"mutants: [1-9]", "--",
                           "echo", "mutants: 5")
        self.assertEqual(sbx.EXIT_NO_OUTPUT, ng.returncode)
        self.assertEqual(0, ok.returncode)

    def test_baseline_failure_aborts_before_main(self) -> None:
        """変異なしの実行が失敗したら、本体を実行せず 65 を返す。"""
        marker = self.root / "main-ran"
        done = self.run_tool(
            "--baseline", "sh -c 'exit 1'", "--",
            "sh", "-c", 'touch "$MARK"', MARK=str(marker),
            )
        self.assertEqual(sbx.EXIT_BASELINE, done.returncode)
        self.assertFalse(marker.exists())

    def test_collect_missing_path_is_reported(self) -> None:
        """持ち帰れないパスは、メッセージに出るが、実行は失敗しない。"""
        done = self.run_tool("--collect", "nothing", "--", "true")
        self.assertEqual(0, done.returncode)
        self.assertIn("持ち帰れなかった", done.stderr)

    def test_doctor_runs(self) -> None:
        """doctor が、機能の一覧を表示する。"""
        done = subprocess.run(
            [sys.executable, "-B", str(TOOL), "doctor"],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(0, done.returncode)
        self.assertIn("unshare", done.stdout)


class TestRefusals(SandboxTestCase):
    """複製の場所・引数の検査: 拒否して、何も消さない。"""

    def assert_refused(self, done: subprocess.CompletedProcess[str]) -> None:
        """終了コード 64 で拒否され、プロジェクトが残っていることを確かめる。"""
        self.assertEqual(sbx.EXIT_REFUSED, done.returncode, done.stderr)
        self.assertEqual("original\n", (self.proj / "a.txt").read_text())
        self.assertEqual("bbb\n", (self.proj / "sub" / "b.txt").read_text())

    def refuse(self, sandbox: Path, *extra: str) -> None:
        """この複製の場所を拒否することを確かめる。"""
        done = subprocess.run(
            [sys.executable, "-B", str(TOOL), "run",
             "--project", str(self.proj), "--sandbox", str(sandbox),
             *extra, "--", "true"],
            cwd=self.work, env=self.env(), capture_output=True, text=True,
            check=False,
        )
        self.assert_refused(done)

    def test_sandbox_overlapping_project(self) -> None:
        """プロジェクトと同じ・中・祖先の場所は、拒否する。"""
        self.refuse(self.proj)
        self.refuse(self.proj / "sub")
        self.refuse(self.proj / "newdir")
        self.refuse(self.root)

    def test_sandbox_containing_guarded_places(self) -> None:
        """HOME・作業ディレクトリ・保護するパスを含む場所は、拒否する。"""
        self.refuse(self.home)
        self.refuse(Path("/"))
        self.refuse(self.work)
        guarded = self.root / "guarded"
        (guarded / "inner").mkdir(parents=True)
        (guarded / "inner" / "f").write_text("x")
        self.refuse(guarded, "--protect", str(guarded / "inner" / "f"))

    def test_unmarked_non_empty_dir_is_refused_and_kept(self) -> None:
        """印のない空でないディレクトリは、拒否し、中身を消さない。"""
        victim = self.root / "victim"
        (victim / "src").mkdir(parents=True)
        (victim / "src" / "keep.txt").write_text("keep")
        self.refuse(victim)
        self.assertEqual("keep", (victim / "src" / "keep.txt").read_text())

    def test_sandbox_is_a_file(self) -> None:
        """複製の場所がファイルなら、拒否する。"""
        file = self.root / "afile"
        file.write_text("x")
        self.refuse(file)
        self.assertEqual("x", file.read_text())

    def test_missing_project_command_and_secret_env(self) -> None:
        """存在しないプロジェクト・コマンドなし・機密の環境変数は、拒否する。"""
        missing = subprocess.run(
            [sys.executable, "-B", str(TOOL), "run",
             "--project", str(self.root / "none"), "--", "true"],
            env=self.env(), capture_output=True, text=True, check=False,
        )
        self.assertEqual(sbx.EXIT_REFUSED, missing.returncode)
        self.assertEqual(sbx.EXIT_REFUSED, self.run_tool().returncode)
        secret = self.run_tool("--env", "MY_API_TOKEN", "--", "true")
        self.assertEqual(sbx.EXIT_REFUSED, secret.returncode)
        allowed = self.run_tool(
            "--env", "MY_API_TOKEN", "--allow-secret-env", "--", "true")
        self.assertEqual(0, allowed.returncode, allowed.stderr)

    def test_symlink_in_project_is_refused(self) -> None:
        """プロジェクトのシンボリックリンクは、拒否する。除外すれば通る。"""
        outside = self.root / "outside.txt"
        outside.write_text("outside")
        (self.proj / "link").symlink_to(outside)
        done = self.run_tool("--", "true")
        self.assert_refused(done)
        self.assertIn("シンボリックリンク", done.stderr)
        self.assertIn("--exclude 'link'", done.stderr)
        ok = self.run_tool("--exclude", "link", "--", "true")
        self.assertEqual(0, ok.returncode, ok.stderr)
        self.assertEqual("outside", outside.read_text())

    def test_unit_validate_paths_rejects_mount_ancestor(self) -> None:
        """マウントの場所を含む複製の場所は、拒否する。"""
        mount = self.root / "area" / "mnt"
        mount.mkdir(parents=True)
        with self.assertRaises(sbx.RefusedError):
            sbx.validate_paths(
                self.proj, (self.root / "area").resolve(), [], [mount]
            )


class TestDetection(SandboxTestCase):
    """事後の検知: 元のファイルの変更、残ったプロセス・一時ファイル。"""

    def test_write_to_project_is_detected(self) -> None:
        """変異体が、絶対パスで元のファイルを書くと、70 を返す。"""
        done = self.run_tool(
            "--", "sh", "-c", 'echo evil > "$P/a.txt"', P=str(self.proj))
        self.assertEqual(sbx.EXIT_CHANGED, done.returncode, done.stderr)
        self.assertIn(str(self.proj / "a.txt"), self.report()["changed_files"])

    def test_delete_and_create_in_project_are_detected(self) -> None:
        """削除と、新しいファイルの作成も検知する。"""
        deleted = self.run_tool(
            "--", "sh", "-c", 'rm "$P/sub/b.txt"', P=str(self.proj))
        self.assertEqual(sbx.EXIT_CHANGED, deleted.returncode)
        (self.proj / "sub" / "b.txt").write_text("bbb\n")
        created = self.run_tool(
            "--", "sh", "-c", 'touch "$P/new.txt"', P=str(self.proj))
        self.assertEqual(sbx.EXIT_CHANGED, created.returncode)

    def test_git_dir_is_checked_by_metadata(self) -> None:
        """.git は、複製に入らないが、変更を検知する。"""
        (self.proj / ".git").mkdir()
        head = self.proj / ".git" / "HEAD"
        head.write_text("ref: refs/heads/main\n")
        listing = self.run_tool("--", "ls", "-a")
        self.assertNotIn(".git", listing.stdout.split())
        done = self.run_tool(
            "--", "sh", "-c", 'echo x >> "$H"', H=str(head))
        self.assertEqual(sbx.EXIT_CHANGED, done.returncode)

    def test_protect_paths_are_checked(self) -> None:
        """--protect と --protect-meta の追加のパスの変更を、検知する。"""
        notes = self.root / "notes"
        notes.mkdir()
        (notes / "n.md").write_text("n")
        single = self.root / "single.txt"
        single.write_text("s")
        done = self.run_tool(
            "--protect", str(notes), "--protect-meta", str(single), "--",
            "sh", "-c", 'echo z >> "$N/n.md"', N=str(notes))
        self.assertEqual(sbx.EXIT_CHANGED, done.returncode)
        (notes / "n.md").write_text("n")
        done = self.run_tool(
            "--protect", str(notes), "--protect-meta", str(single), "--",
            "sh", "-c", 'echo z >> "$S"', S=str(single))
        self.assertEqual(sbx.EXIT_CHANGED, done.returncode)

    def test_temp_leak_is_detected_and_clean_run_is_not(self) -> None:
        """一時領域に残したものを検知する。残さなければ検知しない。"""
        clean = self.run_tool("--", "true")
        self.assertEqual(0, clean.returncode, clean.stderr)
        leak = self.tmp / "leftover-dir"
        done = self.run_tool(
            "--", "sh", "-c", 'mkdir "$L"', L=str(leak))
        self.assertEqual(sbx.EXIT_LEFTOVER, done.returncode)
        self.assertIn("leftover-dir", self.report()["leaked_names"])
        shutil.rmtree(leak)
        off = self.run_tool(
            "--no-leak-check", "--", "sh", "-c", 'mkdir "$L"', L=str(leak))
        self.assertEqual(0, off.returncode)

    def test_escaped_process_is_detected_and_killed(self) -> None:
        """プロセスグループを抜けたプロセスを、検知して止める。"""
        pidfile = self.root / "pid"
        done = self.run_tool(
            "--", "sh", "-c",
            'setsid sleep 300 >/dev/null 2>&1 & echo $! > "$F"; sleep 0.3',
            F=str(pidfile))
        self.assertEqual(sbx.EXIT_LEFTOVER, done.returncode, done.stderr)
        pid = int(pidfile.read_text())
        self.assertTrue(wait_until(lambda: not alive(pid), 5))

    def test_background_process_in_group_is_killed(self) -> None:
        """終了時に残った、同じグループの子孫を、検知して止める。"""
        pidfile = self.root / "pid"
        done = self.run_tool(
            "--", "sh", "-c",
            'sleep 300 >/dev/null 2>&1 & echo $! > "$F"', F=str(pidfile))
        self.assertEqual(sbx.EXIT_LEFTOVER, done.returncode, done.stderr)
        pid = int(pidfile.read_text())
        self.assertTrue(wait_until(lambda: not alive(pid), 5))


class TestProcessControl(SandboxTestCase):
    """時間切れ・中断・親の強制終了・同時実行・資源の上限。"""

    COMMAND = ("sh", "-c", 'sleep 300 & echo $! > "$F"; wait')

    def start_sleeper(self) -> tuple[subprocess.Popen[str], int]:
        """孫のプロセスを持つコマンドを起動し、孫の PID を返す。"""
        pidfile = self.root / "pid"
        pidfile.unlink(missing_ok=True)
        proc = self.start_tool("--grace", "3", "--", *self.COMMAND,
                               F=str(pidfile))
        self.assertTrue(wait_until(
            lambda: pidfile.exists() and pidfile.read_text().strip() != ""))
        return proc, int(pidfile.read_text())

    def test_timeout_stops_children_and_grandchildren(self) -> None:
        """時間切れで、子と孫が止まり、124 を返す。"""
        pidfile = self.root / "pid"
        done = self.run_tool(
            "--timeout", "1", "--grace", "2", "--", *self.COMMAND,
            F=str(pidfile))
        self.assertEqual(sbx.EXIT_TIMEOUT, done.returncode, done.stderr)
        self.assertTrue(wait_until(lambda: not alive(int(pidfile.read_text()))))
        self.assertFalse((self.sandbox / "src").exists())

    def test_sigint_and_sigterm_stop_all(self) -> None:
        """中断のシグナルで、孫まで止まり、複製が消え、75 を返す。"""
        for sig in (signal.SIGINT, signal.SIGTERM):
            proc, grandchild = self.start_sleeper()
            proc.send_signal(sig)
            proc.communicate(timeout=20)
            self.assertEqual(sbx.EXIT_INTERRUPTED, proc.returncode, sig)
            self.assertTrue(
                wait_until(lambda pid=grandchild: not alive(pid), 5), sig)
            self.assertFalse((self.sandbox / "src").exists(), sig)

    def test_sigkill_of_tool_is_handled_by_watchdog(self) -> None:
        """ツールを SIGKILL で止めても、孫が止まり、複製が消える。"""
        proc, grandchild = self.start_sleeper()
        self.assertTrue((self.sandbox / "src").exists())
        proc.kill()
        proc.communicate(timeout=10)
        self.assertTrue(wait_until(lambda: not alive(grandchild), 10))
        self.assertTrue(wait_until(
            lambda: not (self.sandbox / "src").exists(), 10))

    def test_same_sandbox_cannot_run_twice(self) -> None:
        """同じ複製の場所の同時の実行は、73 で拒否する。"""
        proc, _ = self.start_sleeper()
        second = self.run_tool("--", "true")
        self.assertEqual(sbx.EXIT_LOCKED, second.returncode, second.stderr)
        proc.terminate()
        proc.communicate(timeout=20)

    def test_memory_limit_is_applied(self) -> None:
        """--mem-mb の上限を超える確保は、失敗する。"""
        code = "x = bytearray(400 * 1024 * 1024); print(len(x))"
        done = self.run_tool(
            "--mem-mb", "100", "--", sys.executable, "-c", code)
        self.assertNotEqual(0, done.returncode)
        self.assertIn("MemoryError", done.stdout)


@unittest.skipUnless(HAS_NETNS, "unshare -Urn が使えない環境")
class TestNetwork(SandboxTestCase):
    """ネットワークの遮断。"""

    SELF_CONNECT = (
        "import socket\n"
        "s = socket.socket(); s.bind(('127.0.0.1', 0)); s.listen(1)\n"
        "socket.create_connection(s.getsockname(), 2)\n"
    )

    def outer_connect(self, *extra: str) -> int:
        """テストの側のサーバーへ、コマンドから接続し、終了コードを返す。"""
        with socket.socket() as server:
            server.bind(("127.0.0.1", 0))
            server.listen(1)
            code = (
                "import socket;"
                f"socket.create_connection(('127.0.0.1', "
                f"{server.getsockname()[1]}), 2)"
            )
            return self.run_tool(
                *extra, "--", sys.executable, "-c", code).returncode

    def test_outside_is_unreachable_except_with_net_on(self) -> None:
        """外側のサーバーへは、既定と none では届かず、on では届く。"""
        self.assertNotEqual(0, self.outer_connect())
        self.assertNotEqual(0, self.outer_connect("--net", "none"))
        self.assertEqual(0, self.outer_connect("--net", "on"))
        self.assertFalse(self.report()["network_isolated"])

    def test_loopback_is_usable_by_default_but_not_with_none(self) -> None:
        """複製の中のローカルホストは、既定では使え、none では使えない。"""
        usable = self.run_tool("--", sys.executable, "-c", self.SELF_CONNECT)
        self.assertEqual(0, usable.returncode, usable.stderr)
        self.assertEqual("loopback", self.report()["network_mode"])
        blocked = self.run_tool(
            "--net", "none", "--", sys.executable, "-c", self.SELF_CONNECT)
        self.assertNotEqual(0, blocked.returncode)

    def test_only_loopback_interface_exists(self) -> None:
        """既定では、ネットワークのインタフェースは lo だけである。"""
        done = self.run_tool(
            "--", sys.executable, "-c",
            "import sys; print([l.split(':')[0].strip() "
            "for l in open('/proc/net/dev').readlines()[2:]])")
        self.assertIn("['lo']", done.stdout)


@unittest.skipUnless(CAN_DROP, "root と setpriv が必要")
class TestDropUid(SandboxTestCase):
    """uid の降格。"""

    def test_runs_as_unprivileged_uid(self) -> None:
        """降格した uid は、複製の中には書けるが、元のプロジェクトには書けない。

        ネットワークの名前空間の中では、uid が 0 に見える。このため、複製の中に
        作ったファイルの所有者（名前空間の外から見た uid）で、降格を確かめる。
        """
        for path in (self.root, self.proj):
            path.chmod(0o755)
        done = self.run_tool(
            "--drop-uid", "61000", "--keep", "--",
            "sh", "-c", 'echo ok > w.txt; ! (echo x > "$P/a.txt")',
            P=str(self.proj))
        self.assertEqual(0, done.returncode, done.stderr + done.stdout)
        self.assertEqual(61000, (self.sandbox / "src" / "w.txt").stat().st_uid)
        self.assertEqual("original\n", (self.proj / "a.txt").read_text())


class TestValidatePaths(SandboxTestCase):
    """validate_paths の単体テスト。

    他の拒否の理由（空でない場所）と重ならないよう、存在しない場所か、
    空の場所だけを使う。各テストは、検査の 1 つだけが働くようにする。
    """

    def check(self, sandbox: Path, **kw: object) -> None:
        """この場所が、拒否されることを確かめる。"""
        protect = kw.get("protect", [])
        mounts = kw.get("mounts", [])
        with self.assertRaises(sbx.RefusedError):
            sbx.validate_paths(self.proj, sandbox, protect, mounts)  # type: ignore[arg-type]

    @contextlib.contextmanager
    def cwd(self, path: Path):  # type: ignore[no-untyped-def]
        """作業ディレクトリを、一時的に変える。"""
        old = Path.cwd()
        os.chdir(path)
        try:
            yield
        finally:
            os.chdir(old)

    def test_ok_for_unrelated_new_place(self) -> None:
        """無関係な、存在しない場所は、許可する。"""
        sbx.validate_paths(self.proj, self.root / "free" / "x", [], [])

    def test_shallow_place(self) -> None:
        """深さが 3 未満の場所は、他に理由がなくても、拒否する。"""
        self.check(Path("/mutsbx-depth-test"))

    def test_overlap_with_project(self) -> None:
        """プロジェクトの中・祖先の場所を、それぞれ拒否する。

        祖先は、プロジェクトを含むため空でない。印を置いて、空でない場所の
        拒否と重ならないようにする。
        """
        self.check(self.proj / "inside")
        (self.root / sbx.MARKER_NAME).write_text(sbx.MARKER_TEXT)
        outside = str(TOOL.parent)  # 偽の HOME と作業ディレクトリは、root の外
        with unittest.mock.patch.dict(os.environ, {"HOME": outside}):
            with self.cwd(TOOL.parent):
                self.check(self.root)

    def test_tool_directory(self) -> None:
        """本ツールの置き場所を含む場所は、拒否する（印を置いた偽の場所で）。"""
        fake = self.root / "fake"
        (fake / "bin").mkdir(parents=True)
        (fake / sbx.MARKER_NAME).write_text(sbx.MARKER_TEXT)
        with unittest.mock.patch.object(
            sbx, "__file__", str(fake / "bin" / "tool.py")
        ):
            with unittest.mock.patch.dict(os.environ, {"HOME": str(self.home)}):
                with self.cwd(self.work):
                    self.check(fake)

    def test_home(self) -> None:
        """HOME と同じ場所は、拒否する（HOME は、空の偽物にする）。"""
        with unittest.mock.patch.dict(os.environ, {"HOME": str(self.home)}):
            with self.cwd(self.work):
                self.check(self.home)

    def test_cwd(self) -> None:
        """作業ディレクトリを含む場所は、拒否する。"""
        with unittest.mock.patch.dict(os.environ, {"HOME": str(self.home)}):
            with self.cwd(self.work):
                self.check(self.work)

    def test_protect_and_mounts(self) -> None:
        """保護するパス・マウントの場所を含む場所は、それぞれ拒否する。"""
        with unittest.mock.patch.dict(os.environ, {"HOME": str(self.home)}):
            with self.cwd(self.work):
                area = self.root / "area"
                self.check(area, protect=[area / "p"])
                self.check(area, mounts=[area / "m"])

    def test_marker_must_have_exact_text(self) -> None:
        """印のファイルがあっても、内容が違えば、空でない場所を拒否する。"""
        place = self.root / "marked"
        place.mkdir()
        (place / sbx.MARKER_NAME).write_text("other\n")
        with self.cwd(self.work):
            self.check(place)
        (place / sbx.MARKER_NAME).write_text(sbx.MARKER_TEXT)
        with self.cwd(self.work):
            sbx.validate_paths(self.proj, place, [], [])


class TestMoreDetection(SandboxTestCase):
    """指紋・一時領域・持ち帰り・終了コードの、追加のテスト。"""

    def test_protect_meta_detects_same_size_rewrite(self) -> None:
        """大きさが同じでも、更新時刻の変更を、検知する。"""
        single = self.root / "single.txt"
        single.write_text("s")
        done = self.run_tool(
            "--protect-meta", str(single), "--", "sh", "-c",
            'touch -d "2001-01-01 00:00:00" "$S"', S=str(single))
        self.assertEqual(sbx.EXIT_CHANGED, done.returncode, done.stderr)

    def test_symlink_target_change_in_protected_dir_is_detected(self) -> None:
        """保護するディレクトリの中のリンクの向き先の変更を、検知する。"""
        area = self.root / "area"
        area.mkdir()
        (area / "link").symlink_to("one")
        done = self.run_tool(
            "--protect", str(area), "--", "sh", "-c",
            'ln -sfn two "$A/link"', A=str(area))
        self.assertEqual(sbx.EXIT_CHANGED, done.returncode, done.stderr)

    def test_missing_protect_path_is_refused(self) -> None:
        """存在しない保護のパスは、拒否する。"""
        done = self.run_tool("--protect", str(self.root / "none"), "--", "true")
        self.assertEqual(sbx.EXIT_REFUSED, done.returncode)

    def test_home_leak_is_detected(self) -> None:
        """HOME の直下に作ったものを、検知する。"""
        done = self.run_tool(
            "--", "sh", "-c", 'mkdir "$H/leaked"', H=str(self.home))
        self.assertEqual(sbx.EXIT_LEFTOVER, done.returncode)
        self.assertIn("leaked", self.report()["leaked_names"])

    def test_default_sandbox_place_is_not_a_leak(self) -> None:
        """既定の複製の場所（一時領域の下）と、ロックは、残ったものに数えない。"""
        done = self.run_tool("--", "true", sandbox=False)
        self.assertEqual(0, done.returncode, done.stderr)
        self.assertTrue(any(self.tmp.glob("mutation-sandbox-*")))

    def test_collect_outside_of_copy_is_not_copied(self) -> None:
        """複製の外を指す --collect は、持ち帰らない。"""
        done = self.run_tool("--collect", "../home", "--collect", "../out",
                             "--", "true")
        self.assertEqual(0, done.returncode)
        self.assertFalse((self.sandbox / "out" / "collected").exists())

    def test_keep_leaves_workdirs_and_default_removes_them(self) -> None:
        """--keep なら複製が残り、なければ消える。"""
        self.run_tool("--keep", "--", "true")
        self.assertTrue((self.sandbox / "src" / "a.txt").exists())
        self.run_tool("--", "true")
        self.assertFalse((self.sandbox / "src").exists())

    def test_drop_uid_requires_root(self) -> None:
        """root でなければ、--drop-uid を拒否する。"""
        args = sbx.build_parser().parse_args([
            "run", "--project", str(self.proj),
            "--sandbox", str(self.root / "free" / "x"),
            "--drop-uid", "61000", "--", "true"])
        with unittest.mock.patch.object(os, "getuid", return_value=1000):
            with self.assertRaises(sbx.RefusedError):
                sbx.make_config(args)

    def test_command_not_startable_without_wrapper(self) -> None:
        """遮断なしで、起動できないコマンドは、63 で報告する。"""
        done = self.run_tool("--net", "on", "--", "no-such-command-xyz")
        self.assertEqual(sbx.EXIT_NOT_RUNNABLE, done.returncode)
        self.assertIn("起動できない", done.stderr)

    def test_command_not_found_is_reported_without_traceback(self) -> None:
        """起動できないコマンドは、63 で報告し、複製を後始末する。"""
        done = self.run_tool("--", "no-such-command-xyz")
        self.assertEqual(sbx.EXIT_NOT_RUNNABLE, done.returncode)
        self.assertNotIn("Traceback", done.stderr)
        self.assertFalse((self.sandbox / "src").exists())

    def test_cannot_isolate_network_without_unshare(self) -> None:
        """unshare がなければ、既定では 72 で拒否し、--net on なら動く。"""
        no_unshare = {"PATH": "/nonexistent"}
        refused = self.run_tool("--", "/bin/true", parent_env=no_unshare)
        allowed = self.run_tool("--net", "on", "--", "/bin/true",
                                parent_env=no_unshare)
        self.assertEqual(sbx.EXIT_NO_NETNS, refused.returncode)
        self.assertEqual(0, allowed.returncode, allowed.stderr)


class TestProcessDetails(SandboxTestCase):
    """停止の手順（TERM の後に KILL）の追加のテスト。"""

    def test_term_is_sent_first_and_is_enough(self) -> None:
        """TERM で止まるコマンドは、猶予の秒数を待たずに止まる。"""
        started = time.monotonic()
        done = self.run_tool(
            "--timeout", "1", "--grace", "20", "--", "sleep", "300")
        self.assertEqual(sbx.EXIT_TIMEOUT, done.returncode)
        self.assertLess(time.monotonic() - started, 10)

    def test_kill_follows_when_term_is_ignored(self) -> None:
        """TERM を無視するコマンドは、猶予の後に KILL で止める。"""
        pidfile = self.root / "pid"
        done = self.run_tool(
            "--timeout", "1", "--grace", "1", "--", "sh", "-c",
            'trap "" TERM; sleep 300 & echo $! > "$F";'
            " while :; do sleep 1; done",
            F=str(pidfile), timeout=30)
        self.assertEqual(sbx.EXIT_TIMEOUT, done.returncode, done.stderr)
        pid = int(pidfile.read_text())
        self.assertTrue(wait_until(lambda: not alive(pid), 5))


class TestProcessHelpers(SandboxTestCase):
    """zombie の判定・印の検索・削除の守りの単体テスト。"""

    def test_is_zombie(self) -> None:
        """回収されていない終了済みのプロセスは zombie、動作中は違う。"""
        child = subprocess.Popen(["true"])
        running = subprocess.Popen(["sleep", "30"])
        try:
            self.assertTrue(wait_until(lambda: sbx.is_zombie(child.pid)))
            self.assertFalse(sbx.is_zombie(running.pid))
        finally:
            running.kill()
            running.wait()
            child.wait()

    def test_tagged_processes_excludes_itself(self) -> None:
        """自分自身は、印があっても、結果に含めない。"""
        tag = "self-tag-abc"
        code = (
            "import os, sys; sys.path.insert(0, sys.argv[1]);"
            "import mutation_sandbox as m;"
            f"print(os.getpid() in m.tagged_processes('{tag}', m.Path('/x')))"
        )
        done = subprocess.run(
            [sys.executable, "-B", "-c", code, str(TOOL.parent)],
            env={"PATH": os.environ["PATH"], sbx.TAG_ENV: tag},
            capture_output=True, text=True, check=False)
        self.assertEqual("False", done.stdout.strip(), done.stderr)

    def test_remove_tree_only_removes_workdirs_of_sandbox(self) -> None:
        """作業ディレクトリ（src・home・tmp）以外と、外の場所は、削除しない。"""
        sandbox = self.root / "sb"
        (sandbox / "src").mkdir(parents=True)
        (sandbox / "out").mkdir()
        outside = self.root / "outside"
        outside.mkdir()
        (sandbox.parent / "src").mkdir()
        for path in (sandbox / "out", outside, sandbox.parent / "src"):
            with self.assertRaises(sbx.RefusedError):
                sbx.remove_tree(path, sandbox)
            self.assertTrue(path.exists())
        sbx.remove_tree(sandbox / "src", sandbox)
        self.assertFalse((sandbox / "src").exists())


class TestUnits(unittest.TestCase):
    """純粋な関数の単体テスト。"""

    def test_diff_fingerprints(self) -> None:
        """追加・削除・変更の全てを、差として返す。"""
        before = {"a": "1", "b": "2", "c": "3"}
        after = {"a": "1", "b": "X", "d": "4"}
        self.assertEqual(["b", "c", "d"],
                         sbx.diff_fingerprints(before, after))
        self.assertEqual([], sbx.diff_fingerprints(before, dict(before)))

    def test_child_exit(self) -> None:
        """63 以下はそのまま、64 以上は 63 にする。"""
        self.assertEqual(
            [0, 1, 63, 63, 63],
            [sbx.child_exit(c) for c in (0, 1, 63, 64, 255)])

    def test_is_excluded(self) -> None:
        """名前または相対パスが、パターンに一致するか。"""
        self.assertTrue(sbx.is_excluded("x/target", "target", ("target",)))
        self.assertTrue(sbx.is_excluded("a/b.log", "b.log", ("*.log",)))
        self.assertFalse(sbx.is_excluded("a/b.txt", "b.txt", ("*.log",)))

    def test_leaked_names(self) -> None:
        """新しい名前から、許可したものを除く。読めなければ空。"""
        self.assertEqual(["n"], sbx.leaked_names({"o"}, {"o", "n", "ok"},
                                                 {"ok"}))
        self.assertEqual([], sbx.leaked_names(None, {"x"}, set()))

    def test_secret_name_pattern(self) -> None:
        """機密らしい名前を検出し、通常の名前は検出しない。"""
        for name in ("GITHUB_TOKEN", "AWS_REGION", "DB_PASSWORD",
                     "MY_API_KEY", "SSH_AUTH_SOCK", "ANTHROPIC_FOO"):
            self.assertTrue(sbx.SECRET_NAME.search(name), name)
        for name in ("PATH", "CARGO_HOME", "RUSTUP_HOME", "LANG"):
            self.assertFalse(sbx.SECRET_NAME.search(name), name)

    def test_tagged_processes_uses_environment_not_arguments(self) -> None:
        """印は、引数でなく環境変数で探す。印のないプロセスは、見つけない。"""
        tag = "unit-tag-xyz"
        env = {"PATH": os.environ["PATH"], sbx.TAG_ENV: tag}
        proc = subprocess.Popen(["sleep", "30"], env=env)
        try:
            nowhere = Path("/nonexistent")
            self.assertTrue(wait_until(
                lambda: proc.pid in sbx.tagged_processes(tag, nowhere)))
            self.assertNotIn(proc.pid, sbx.tagged_processes("other", nowhere))
        finally:
            proc.kill()
            proc.wait()


if __name__ == "__main__":
    unittest.main()
