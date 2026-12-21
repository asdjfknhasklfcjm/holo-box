"""Isolated upgrade tests. Never call launchctl or open a live application profile."""
import importlib.util
import json
import plistlib
import sqlite3
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import Mock

SCRIPT = Path(__file__).with_name("install-collector-macos.py")


class Installer(unittest.TestCase):
    def setUp(self):
        spec = importlib.util.spec_from_file_location("collector_installer", SCRIPT)
        self.app = m = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(m)
        root = tempfile.TemporaryDirectory()
        self.addCleanup(root.cleanup)
        base = Path(root.name).resolve()
        m.DATA = base / "collector"
        m.DESKTOP = base / "desktop"
        m.PLIST = base / "LaunchAgents" / (m.LABEL + ".plist")
        m.DATA.mkdir()
        m.DESKTOP.mkdir()
        self.bundle = base / "test.app"
        contents = self.bundle / "Contents"
        (contents / "MacOS").mkdir(parents=True)
        (contents / "MacOS/holo-box").write_text("new-binary")
        (contents / "Info.plist").write_bytes(plistlib.dumps({
            "CFBundleIdentifier":"com.holobox.desktop", "CFBundleExecutable":"holo-box"}))
        self.active = False
        m.loaded = lambda: self.active
        m.start = Mock(side_effect=self.launch)
        m.run = Mock(side_effect=self.execute)
        m.wait_ready = Mock()
        self.config = m.DESKTOP / "collector.json"
        self.binary = m.DATA / "holo-box"
        self.source = m.DESKTOP / "holo-box.sqlite3"
        self.service = m.DATA / self.source.name
        self.writer = sqlite3.connect(self.source)
        self.addCleanup(self.writer.close)
        self.writer.execute("PRAGMA journal_mode=WAL")
        self.writer.execute("CREATE TABLE config(key TEXT PRIMARY KEY, data TEXT)")
        self.writer.execute("INSERT INTO config VALUES('test','original')")
        self.writer.commit()

    def launch(self, restarting):
        self.assertFalse(self.active)
        self.assertTrue(self.binary.is_file())
        self.active = True

    def execute(self, command, *args):
        if command == "/bin/launchctl":
            self.assertEqual(args[0], "bootout")
            self.assertTrue(self.active)
            self.active = False
        else:
            self.assertIn(command, ("/usr/bin/codesign", "/usr/bin/plutil"))

    def existing(self):
        m = self.app
        m.PLIST.parent.mkdir()
        m.PLIST.write_bytes(plistlib.dumps({
            "Label": m.LABEL, "ProgramArguments":[str(self.binary),"--collector",str(m.DATA)],
            "KeepAlive":False}))
        self.binary.write_text("old-binary")
        (m.DATA / "token").write_text("temporary-test-value")
        self.config.write_text(json.dumps({"url":m.ADDRESS,"tokenFile":str(m.DATA/"token")}))
        with closing(sqlite3.connect(self.service)) as c:
            self.writer.backup(c)
            c.execute("UPDATE config SET data='independent'")
            c.commit()
        self.active = True

    def read_value(self,path):
        with closing(sqlite3.connect(path.as_uri()+"?mode=ro",uri=True)) as db:
            return db.execute("SELECT data FROM config WHERE key='test'").fetchone()[0]

    def test_initial_install_includes_wal(self):
        self.app.install(self.bundle)
        self.assertTrue(self.active)
        self.assertEqual(self.read_value(self.service),"original")
        self.assertTrue(self.config.is_file())
        self.assertFalse(any(self.app.DATA.glob("*.sqlite3-*")))

    def test_closed_wal_file_without_sidecars_is_copied(self):
        self.assertEqual(self.writer.execute("PRAGMA wal_checkpoint(TRUNCATE)").fetchone(),(0,0,0))
        self.writer.close()
        self.app.DESKTOP = self.source.parent / "closed"
        self.app.DESKTOP.mkdir()
        self.source = self.source.rename(self.app.DESKTOP / self.source.name)
        self.assertFalse(list(self.source.parent.glob("*.sqlite3-*")))
        self.app.install(self.bundle)
        self.assertEqual(self.read_value(self.service),"original")
        self.assertEqual(self.read_value(self.source),"original")

    def test_missing_source_cannot_be_created_by_backup(self):
        with self.assertRaises(sqlite3.OperationalError):
            self.app.database_copy(self.service, self.app.DATA / "new-copy.db")
        self.assertFalse(self.service.exists())

    def test_preserves_both_databases_and_previous_version(self):
        self.existing()
        self.app.install(self.bundle)
        bank, = (self.app.DATA / "service-backups").iterdir()
        self.assertFalse(bank.stat().st_mode & 0o077)
        self.assertEqual(self.read_value(bank / "desktop.sqlite3"),"original")
        self.assertEqual(self.read_value(bank / "collector.sqlite3"),"independent")
        self.assertEqual(self.read_value(self.service),"independent")
        self.assertEqual((bank / "holo-box").read_text(),"old-binary")
        self.assertEqual(self.binary.read_text(),"new-binary")
        self.app.wait_ready.assert_called_once_with("temporary-test-value")

    def test_failed_health_check_restarts_old_program_without_reverting_new_rows(self):
        self.existing()
        def verify(_):
            if self.binary.read_text()=="new-binary":
                with closing(sqlite3.connect(self.service)) as db:
                    db.execute("UPDATE config SET data='new-data'")
                    db.commit()
                raise RuntimeError("not ready")
        self.app.wait_ready.side_effect = verify
        with self.assertRaisesRegex(RuntimeError,"已还原"):
            self.app.install(self.bundle)
        self.assertTrue(self.active)
        self.assertEqual(self.app.start.call_count,2)
        self.assertEqual(self.binary.read_text(),"old-binary")
        self.assertFalse(plistlib.loads(self.app.PLIST.read_bytes())["KeepAlive"])
        self.assertEqual(self.read_value(self.service),"new-data")

    def test_start_failure_reverts_staged_files(self):
        self.existing()
        def start(restarting):
            if self.binary.read_text()=="new-binary":
                raise OSError("launch refused")
            self.launch(restarting)
        self.app.start.side_effect = start
        with self.assertRaisesRegex(RuntimeError,"已还原"):
            self.app.install(self.bundle)
        self.assertTrue(self.active)
        self.assertEqual(self.binary.read_text(),"old-binary")

    def test_initial_launch_failure_keeps_user_data_and_no_configuration(self):
        self.app.wait_ready.side_effect = RuntimeError("unavailable")
        with self.assertRaisesRegex(RuntimeError,"已还原"):
            self.app.install(self.bundle)
        self.assertFalse(self.active)
        self.assertFalse(self.config.exists() or self.binary.exists() or self.app.PLIST.exists())
        self.assertEqual(self.read_value(self.source),"original")
        self.assertEqual(self.read_value(self.service),"original")

    def test_pending_recovery_prevents_upgrade(self):
        self.existing()
        self.writer.execute("INSERT INTO config VALUES('restore_pending_pair_v1','1')")
        self.writer.commit()
        with self.assertRaisesRegex(RuntimeError,"资料恢复"):
            self.app.install(self.bundle)
        self.app.start.assert_not_called()
        self.assertTrue(self.active)
        self.assertEqual(self.binary.read_text(),"old-binary")

    def test_concurrent_restore_keeps_old_service_running(self):
        self.existing()
        with self.app.exclusive(self.app.DESKTOP / ".restore.lock"):
            with self.assertRaisesRegex(RuntimeError,"正在运行"):
                self.app.install(self.bundle)
        self.app.start.assert_not_called()
        self.assertTrue(self.active)

    def test_corrupt_source_cannot_replace_independent_database(self):
        self.existing()
        self.writer.close()
        self.source.write_bytes(b"invalid sqlite file")
        with self.assertRaises(sqlite3.Error):
            self.app.install(self.bundle)
        self.app.start.assert_not_called()
        self.assertTrue(self.active)
        self.assertEqual(self.read_value(self.service),"independent")

    def test_repeated_health_failure_keeps_backups(self):
        self.existing()
        self.app.wait_ready.side_effect = RuntimeError("not ready")
        with self.assertRaisesRegex(RuntimeError, "旧服务仍需检查"):
            self.app.install(self.bundle)
        bank, = (self.app.DATA / "service-backups").iterdir()
        self.assertEqual(self.read_value(bank / "desktop.sqlite3"), "original")
        self.assertEqual(self.read_value(bank / "collector.sqlite3"), "independent")
        self.assertEqual(self.binary.read_text(),"old-binary")

    def test_invalid_job_never_stops_previous_service(self):
        self.existing()
        self.app.PLIST.write_bytes(plistlib.dumps({"Label":"different"}))
        with self.assertRaisesRegex(RuntimeError,"路径"):
            self.app.install(self.bundle)
        self.app.start.assert_not_called()
        self.assertTrue(self.active)


if __name__ == "__main__":
    unittest.main()
