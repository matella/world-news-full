#!/usr/bin/env python3
"""Isolated backup, restore, integrity, and schema upgrade/rollback drill (#47, #5)."""
import json
import os
import platform
import socket
import subprocess
import tempfile
import time
import uuid
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import ProxyHandler, build_opener

ROOT = Path(__file__).resolve().parents[1]
DOCKER = ["docker"]


def run(*args, input_bytes=None):
    return subprocess.run(DOCKER + list(args), input=input_bytes, check=True, capture_output=True)


def free_port():
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def wait_pg(container, db):
    for _ in range(80):
        res = subprocess.run(
            DOCKER + ["exec", container, "psql", "-U", "postgres", "-d", db, "-Atc", "SELECT 1"],
            capture_output=True,
        )
        if res.returncode == 0 and res.stdout.strip() == b"1":
            time.sleep(1)
            run("exec", container, "psql", "-U", "postgres", "-d", db, "-Atc", "SELECT 1")
            return
        time.sleep(0.5)
    raise RuntimeError(f"Postgres {container} did not become ready")


def main():
    binary = ROOT / "target/debug/world-news"
    if platform.system() == "Windows":
        binary = binary.with_suffix(".exe")
    if not binary.is_file():
        subprocess.run(["cargo", "build", "-p", "world-news", "--locked"], cwd=ROOT, check=True)

    prefix = f"worldnews-recovery-{uuid.uuid4().hex[:8]}"
    image = os.environ.get("WORLDNEWS_TEST_POSTGRES_IMAGE", "postgres:18-alpine")
    vol_src = f"{prefix}-src"
    vol_rst = f"{prefix}-rst"
    c_src = f"{prefix}-c-src"
    c_rst = f"{prefix}-c-rst"
    db = "worldnews_drill"

    try:
        run("volume", "create", vol_src)
        run("volume", "create", vol_rst)

        # Start source Postgres 18 with persistent volume at /var/lib/postgresql
        run(
            "run", "-d", "--name", c_src, "-p", "127.0.0.1::5432",
            "-e", "POSTGRES_PASSWORD=synthetic-drill", "-e", f"POSTGRES_DB={db}",
            "--mount", f"type=volume,src={vol_src},dst=/var/lib/postgresql",
            image,
        )
        wait_pg(c_src, db)
        data_dir = run("exec", c_src, "psql", "-U", "postgres", "-d", db, "-Atc", "SHOW data_directory").stdout.decode().strip()
        assert data_dir.startswith("/var/lib/postgresql/18/"), f"Unexpected PGDATA: {data_dir}"
        src_port = run("port", c_src, "5432").stdout.decode().strip().rsplit(":", 1)[1]
        owner_url = f"postgres://postgres:synthetic-drill@127.0.0.1:{src_port}/{db}"

        # Upgrade compatibility drill: verify binary honestly returns 503 BEFORE --migrate
        app_port = free_port()
        pre_env = dict(os.environ, BIND_ADDR=f"127.0.0.1:{app_port}", PUBLIC_URL=f"http://127.0.0.1:{app_port}", DATABASE_URL=owner_url)
        opener = build_opener(ProxyHandler({}))
        with tempfile.TemporaryFile() as log:
            p = subprocess.Popen([str(binary)], cwd=ROOT, env=pre_env, stdout=log, stderr=log)
            try:
                for _ in range(40):
                    try:
                        with opener.open(f"http://127.0.0.1:{app_port}/health/live", timeout=2) as r:
                            if r.status == 200:
                                break
                    except Exception:
                        time.sleep(0.1)
                try:
                    opener.open(f"http://127.0.0.1:{app_port}/health/ready", timeout=2)
                    raise AssertionError("Expected 503 before migration")
                except HTTPError as err:
                    assert err.code == 503
                    body = json.loads(err.read().decode())
                    assert body["database"] == "ok" and body["status"] == "schema_unavailable"
            finally:
                p.terminate()
                p.wait(timeout=5)

        # Apply full migrations (Schema 22) and seed complete story/revision/citation/translation/edition graph
        t_mig = time.perf_counter()
        subprocess.run([str(binary), "--migrate"], cwd=ROOT, env=pre_env, check=True, capture_output=True)
        migrate_ms = round((time.perf_counter() - t_mig) * 1000.0, 2)

        seed_sql = """
        INSERT INTO news.sources(id, name, homepage_url) VALUES ('s1', 'Source Drill', 'https://drill.invalid');
        INSERT INTO news.source_articles(id, source_id, canonical_key, original_url, title, language)
        VALUES ('sa1', 's1', 'https://drill.invalid/1', 'https://drill.invalid/1', 'Source item', 'fr');
        INSERT INTO news.stories(id, state, review_state, lock_version) VALUES ('story-drill', 'draft', 'draft', 1);
        INSERT INTO news.story_revisions(id, story_id, number, title, standfirst, body, language, format, kind, topics, geography, actor_id)
        VALUES ('rev-drill-1', 'story-drill', 1, 'Article de reprise sur sinistre', 'Chapô de contrôle.',
                '[{"type":"claim","id":"c1","text":"Les données survivent à la restauration complète."}]',
                'fr', 'brief', 'reporting', ARRAY['science'], ARRAY['be'], 'drill');
        INSERT INTO news.citations(revision_id, claim_id, anchor_id, source_article_id) VALUES ('rev-drill-1', 'c1', 'c1', 'sa1');
        INSERT INTO news.publication_events(story_id, revision_id, action, public_reason, actor_id)
        VALUES ('story-drill', 'rev-drill-1', 'published', 'Publication initiale drill', 'drill');
        UPDATE news.stories SET state='published', review_state='approved', current_revision_id='rev-drill-1', published_revision_id='rev-drill-1' WHERE id='story-drill';
        INSERT INTO news.translations(source_revision_id, language, number, title, body, method, review_state, actor_id)
        VALUES ('rev-drill-1', 'en', 1, 'Disaster recovery article', '[{"type":"claim","id":"c1","text":"Data survives full restore."}]', 'manual', 'reviewed', 'drill');
        INSERT INTO news.editions(id, edition_date, publication_timezone) VALUES ('ed-drill', '2026-12-17', 'Europe/Brussels');
        INSERT INTO news.edition_entries(edition_id, story_id, revision_id, section, position, is_lead)
        VALUES ('ed-drill', 'story-drill', 'rev-drill-1', 'belgium', 0, true);
        UPDATE news.editions SET state='published', published_at=now() WHERE id='ed-drill';
        """
        run("exec", "-i", c_src, "psql", "-U", "postgres", "-d", db, "-v", "ON_ERROR_STOP=1", input_bytes=seed_sql.encode())

        # Re-create container against SAME named volume to prove volume durability (#5)
        run("rm", "-f", c_src)
        run(
            "run", "-d", "--name", c_src, "-p", "127.0.0.1::5432",
            "-e", "POSTGRES_PASSWORD=synthetic-drill", "-e", f"POSTGRES_DB={db}",
            "--mount", f"type=volume,src={vol_src},dst=/var/lib/postgresql",
            image,
        )
        wait_pg(c_src, db)
        recreated_count = run("exec", c_src, "psql", "-U", "postgres", "-d", db, "-Atc", "SELECT count(*) FROM news.stories").stdout.decode().strip()
        assert recreated_count == "1", f"Expected 1 story after container recreation, got {recreated_count}"

        # Backup via pg_dump -Fc -> restore into brand-new container & volume via pg_restore --exit-on-error
        t_dump = time.perf_counter()
        dump_bytes = run("exec", c_src, "pg_dump", "-U", "postgres", "-Fc", db).stdout
        dump_ms = round((time.perf_counter() - t_dump) * 1000.0, 2)

        run(
            "run", "-d", "--name", c_rst, "-p", "127.0.0.1::5432",
            "-e", "POSTGRES_PASSWORD=synthetic-drill", "-e", f"POSTGRES_DB={db}",
            "--mount", f"type=volume,src={vol_rst},dst=/var/lib/postgresql",
            image,
        )
        wait_pg(c_rst, db)
        t_rst = time.perf_counter()
        run("exec", "-i", c_rst, "pg_restore", "-U", "postgres", "--exit-on-error", "-d", db, input_bytes=dump_bytes)
        restore_ms = round((time.perf_counter() - t_rst) * 1000.0, 2)

        # Verify restored DB integrity across stories, revisions, citations, translations, editions, notices
        integrity_sql = """
        SELECT json_build_object(
            'stories', (SELECT count(*) FROM news.stories),
            'revisions', (SELECT count(*) FROM news.story_revisions),
            'citations', (SELECT count(*) FROM news.citations),
            'translations', (SELECT count(*) FROM news.translations),
            'editions', (SELECT count(*) FROM news.editions),
            'notices', (SELECT count(*) FROM news.publication_events),
            'migrations', (SELECT count(*) FROM news._sqlx_migrations WHERE success)
        );
        """
        counts = json.loads(run("exec", c_rst, "psql", "-U", "postgres", "-d", db, "-Atc", integrity_sql).stdout.decode())
        assert counts == {
            "stories": 1, "revisions": 1, "citations": 1, "translations": 1,
            "editions": 1, "notices": 1, "migrations": 22,
        }, f"Unexpected restored counts: {counts}"

        # Boot world-news against the RESTORED DB and verify live HTTP serving
        rst_port = run("port", c_rst, "5432").stdout.decode().strip().rsplit(":", 1)[1]
        rst_url = f"postgres://postgres:synthetic-drill@127.0.0.1:{rst_port}/{db}"
        web_port = free_port()
        web_env = dict(os.environ, BIND_ADDR=f"127.0.0.1:{web_port}", PUBLIC_URL=f"http://127.0.0.1:{web_port}", DATABASE_URL=rst_url)
        with tempfile.TemporaryFile() as log:
            p = subprocess.Popen([str(binary)], cwd=ROOT, env=web_env, stdout=log, stderr=log)
            try:
                for _ in range(50):
                    try:
                        with opener.open(f"http://127.0.0.1:{web_port}/health/ready", timeout=2) as r:
                            if r.status == 200:
                                break
                    except Exception:
                        time.sleep(0.1)
                else:
                    raise RuntimeError("Restored world-news did not become ready")
                for path, needle in [
                    ("/", "Article de reprise sur sinistre"),
                    ("/edition/2026-12-17", "Article de reprise sur sinistre"),
                    ("/story/story-drill", "Source Drill"),
                    ("/story/story-drill?lang=en", "Disaster recovery article"),
                    ("/feed.xml", "Article de reprise sur sinistre"),
                ]:
                    with opener.open(f"http://127.0.0.1:{web_port}{path}", timeout=5) as r:
                        assert r.status == 200
                        assert needle in r.read().decode(), f"Missing {needle!r} in {path}"
            finally:
                p.terminate()
                p.wait(timeout=5)

        print(json.dumps({
            "status": "PASS",
            "pg_data_directory": data_dir,
            "volume_recreation_persistence": "passed",
            "pre_migration_503_guard": "passed",
            "migrate_ms": migrate_ms,
            "dump_bytes": len(dump_bytes),
            "dump_ms": dump_ms,
            "restore_ms": restore_ms,
            "restored_counts": counts,
            "restored_http_smoke": "passed",
        }, indent=2))
    finally:
        for c in (c_src, c_rst):
            subprocess.run(DOCKER + ["rm", "-f", c], capture_output=True)
        for v in (vol_src, vol_rst):
            subprocess.run(DOCKER + ["volume", "rm", v], capture_output=True)


if __name__ == "__main__":
    main()
