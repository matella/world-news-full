#!/usr/bin/env python3
"""Repeatable synthetic-corpus benchmark and cache-invalidation check for world-news (#45)."""
import concurrent.futures
import json
import os
import platform
import socket
import statistics
import subprocess
import sys
import tempfile
import time
import uuid
from pathlib import Path
from urllib.error import HTTPError
from urllib.request import ProxyHandler, Request, build_opener

ROOT = Path(__file__).resolve().parents[1]
DOCKER = ["docker"]


def run(*args, check=True):
    return subprocess.run(DOCKER + list(args), check=check, capture_output=True)


def free_port():
    with socket.socket(socket.AF_INET, socket.SOCK_STREAM) as s:
        s.bind(("127.0.0.1", 0))
        return s.getsockname()[1]


def percentile(samples, p):
    if not samples:
        return 0.0
    ordered = sorted(samples)
    idx = min(len(ordered) - 1, int(round((p / 100.0) * (len(ordered) - 1))))
    return round(ordered[idx], 2)


def main():
    binary = ROOT / "target/debug/world-news"
    if platform.system() == "Windows":
        binary = binary.with_suffix(".exe")
    if not binary.is_file():
        subprocess.run(["cargo", "build", "-p", "world-news", "--locked"], cwd=ROOT, check=True)

    suffix = uuid.uuid4().hex[:10]
    container = f"worldnews-bench-{suffix}"
    db = f"worldnews_disposable_bench_{suffix}"
    try:
        run(
            "run", "-d", "--rm", "--name", container,
            "-p", "127.0.0.1::5432",
            "-e", "POSTGRES_PASSWORD=synthetic-bench",
            "-e", f"POSTGRES_DB={db}",
            os.environ.get("WORLDNEWS_TEST_POSTGRES_IMAGE", "postgres:18-alpine"),
        )
        for _ in range(60):
            if subprocess.run(DOCKER + ["exec", container, "psql", "-U", "postgres", "-d", db, "-Atc", "SELECT 1"], capture_output=True).returncode == 0:
                break
            time.sleep(0.5)
        time.sleep(1)
        pg_port = run("port", container, "5432").stdout.decode().strip().rsplit(":", 1)[1]
        owner_url = f"postgres://postgres:synthetic-bench@127.0.0.1:{pg_port}/{db}"
        reader_url = f"postgres://bench_reader:synthetic-bench-reader@127.0.0.1:{pg_port}/{db}"

        env_owner = dict(os.environ, DATABASE_URL=owner_url, PUBLIC_URL="http://127.0.0.1:3001")
        subprocess.run([str(binary), "--migrate"], cwd=ROOT, env=env_owner, check=True)

        # Seed a documented synthetic corpus: 60 editions, 300 published stories across fr/en/nl/es,
        # citations, translations, and 20 curated threads.
        seed_sql = """
        INSERT INTO news.sources(id, name, homepage_url)
        SELECT 'src-' || g, 'Agence Synthétique ' || g, 'https://src-' || g || '.invalid'
        FROM generate_series(1, 10) g;

        INSERT INTO news.source_articles(id, source_id, canonical_key, original_url, title, language)
        SELECT 'sa-' || g, 'src-' || ((g - 1) % 10 + 1),
               'https://src-' || ((g - 1) % 10 + 1) || '.invalid/a/' || g,
               'https://src-' || ((g - 1) % 10 + 1) || '.invalid/a/' || g,
               'Dépêche source numéro ' || g,
               (ARRAY['fr','en','nl','es'])[(g % 4) + 1]
        FROM generate_series(1, 300) g;

        INSERT INTO news.stories(id, state, review_state, lock_version)
        SELECT 'bench-story-' || g, 'draft', 'draft', 1 FROM generate_series(1, 300) g;

        INSERT INTO news.story_revisions(
            id, story_id, number, title, standfirst, body, language, format, kind, topics, geography, actor_id
        )
        SELECT
            'bench-rev-' || g,
            'bench-story-' || g,
            1,
            'Article synthétique ferroviaire et climat numéro ' || g,
            'Chapô synthétique de référence pour le test de charge ' || g,
            jsonb_build_array(
                jsonb_build_object('type', 'claim', 'id', 'c1', 'text',
                    'Analyse chiffrée sur le rail européen, la transition énergétique et la science en Belgique numéro ' || g),
                jsonb_build_object('type', 'paragraph', 'text',
                    'Paragraphe complémentaire permettant de mesurer le rendu structuré et le comptage de mots.')
            ),
            (ARRAY['fr','en','nl','es'])[(g % 4) + 1],
            (ARRAY['brief','standard','analysis'])[(g % 3) + 1],
            'reporting',
            ARRAY[(ARRAY['science','economy','politics','environment'])[(g % 4) + 1]],
            ARRAY[(ARRAY['be','eu','world'])[(g % 3) + 1]],
            'bench-seed'
        FROM generate_series(1, 300) g;

        INSERT INTO news.citations(revision_id, claim_id, anchor_id, source_article_id)
        SELECT 'bench-rev-' || g, 'c1', 'c1', 'sa-' || g FROM generate_series(1, 300) g;

        INSERT INTO news.publication_events(story_id, revision_id, action, public_reason, actor_id)
        SELECT 'bench-story-' || g, 'bench-rev-' || g, 'published', 'Publication de corpus synthétique', 'bench-seed'
        FROM generate_series(1, 300) g;

        UPDATE news.stories s
        SET state = 'published', review_state = 'approved',
            current_revision_id = 'bench-rev-' || substring(s.id from '[0-9]+$'),
            published_revision_id = 'bench-rev-' || substring(s.id from '[0-9]+$');

        INSERT INTO news.translations(source_revision_id, language, number, title, body, method, review_state, actor_id)
        SELECT 'bench-rev-' || g, 'fr', 1,
               'Traduction française synthétique numéro ' || g,
               jsonb_build_array(jsonb_build_object('type', 'claim', 'id', 'c1', 'text', 'Texte traduit sur la transition ferroviaire.')),
               'manual', 'reviewed', 'bench-seed'
        FROM generate_series(1, 300) g
        WHERE (g % 4) <> 0;

        INSERT INTO news.editions(id, edition_date, publication_timezone)
        SELECT 'bench-ed-' || g, (DATE '2026-01-01' + (g - 1)), 'Europe/Brussels'
        FROM generate_series(1, 60) g;

        INSERT INTO news.edition_entries(edition_id, story_id, revision_id, section, position, is_lead)
        SELECT 'bench-ed-' || (((g - 1) / 5) + 1),
               'bench-story-' || g,
               'bench-rev-' || g,
               (ARRAY['belgium','europe','international','science-tech-economy'])[(g % 4) + 1],
               (g - 1) % 5,
               ((g - 1) % 5) = 0
        FROM generate_series(1, 300) g;

        UPDATE news.editions SET state = 'published', published_at = now();

        INSERT INTO news.threads(id, title, state, lock_version)
        SELECT 'bench-thread-' || g, 'Dossier suivi numéro ' || g, 'active', 1
        FROM generate_series(1, 20) g;

        INSERT INTO news.thread_stories(thread_id, story_id, update_at)
        SELECT 'bench-thread-' || ((g - 1) % 20 + 1),
               'bench-story-' || g,
               now() - make_interval(hours => g)
        FROM generate_series(1, 100) g;

        CREATE ROLE bench_reader LOGIN PASSWORD 'synthetic-bench-reader';
        GRANT USAGE ON SCHEMA news TO bench_reader;
        GRANT SELECT ON news.schema_version, news.public_stories, news.public_revisions,
          news.public_editions, news.public_edition_entries, news.public_citations,
          news.public_notices, news.public_translations, news.public_thread_heads,
          news.public_thread_members TO bench_reader;
        GRANT EXECUTE ON FUNCTION news.resolve_public_thread(text) TO bench_reader;
        ANALYZE;
        """
        subprocess.run(
            DOCKER + ["exec", "-i", container, "psql", "-U", "postgres", "-d", db, "-v", "ON_ERROR_STOP=1"],
            input=seed_sql.encode(),
            check=True,
            capture_output=True,
        )

        # Verify worker healthcheck CLI probe works and terminates cleanly.
        hc_worker = subprocess.run(
            [str(binary), "--healthcheck-worker"],
            cwd=ROOT,
            env=dict(os.environ, DATABASE_URL=reader_url, PUBLIC_URL="http://127.0.0.1:3001"),
            capture_output=True,
            timeout=10,
        )
        assert hc_worker.returncode == 0, hc_worker.stderr.decode()

        port = free_port()
        env_web = dict(
            os.environ,
            BIND_ADDR=f"127.0.0.1:{port}",
            PUBLIC_URL=f"http://127.0.0.1:{port}",
            DATABASE_URL=reader_url,
        )
        with tempfile.TemporaryFile() as log:
            proc = subprocess.Popen([str(binary)], cwd=ROOT, env=env_web, stdout=log, stderr=log)
            try:
                opener = build_opener(ProxyHandler({}))
                base = f"http://127.0.0.1:{port}"
                for _ in range(60):
                    try:
                        with opener.open(f"{base}/health/ready", timeout=3) as r:
                            if r.status == 200:
                                break
                    except Exception:
                        time.sleep(0.1)
                else:
                    raise RuntimeError("world-news did not become ready")

                # Verify built-in HTTP --healthcheck CLI probe works against the running server.
                hc_web = subprocess.run(
                    [str(binary), "--healthcheck", f"{base}/health/live"],
                    cwd=ROOT,
                    capture_output=True,
                    timeout=10,
                )
                assert hc_web.returncode == 0, hc_web.stderr.decode()

                routes = [
                    ("home", "/"),
                    ("edition", "/edition/2026-02-15"),
                    ("story", "/story/bench-story-1"),
                    ("archive", "/archive"),
                    ("search", "/recherche?q=ferroviaire&topic=science"),
                    ("topics", "/sujets"),
                    ("thread", "/sujets/bench-thread-1"),
                    ("rss", "/feed.xml"),
                ]

                results = {}
                for name, path in routes:
                    samples = []
                    for _ in range(15):
                        t0 = time.perf_counter()
                        with opener.open(base + path, timeout=5) as r:
                            assert r.status == 200, f"{path} -> {r.status}"
                            _ = r.read()
                        samples.append((time.perf_counter() - t0) * 1000.0)
                    results[name] = {
                        "count": len(samples),
                        "p50_ms": percentile(samples, 50),
                        "p95_ms": percentile(samples, 95),
                        "max_ms": round(max(samples), 2),
                    }

                # Verify conditional ETag 304 and immediate invalidation on story correction.
                with opener.open(f"{base}/story/bench-story-1", timeout=5) as r:
                    etag_v1 = r.headers.get("ETag")
                    assert etag_v1, "Missing ETag header on public story"
                req_304 = Request(f"{base}/story/bench-story-1", headers={"If-None-Match": etag_v1})
                try:
                    opener.open(req_304, timeout=5)
                    raise AssertionError("Expected 304 Not Modified")
                except HTTPError as err:
                    assert err.code == 304, f"Expected 304, got {err.code}"

                # Correct bench-story-1 and confirm ETag immediately changes (no stale 304!).
                correct_sql = """
                INSERT INTO news.story_revisions(id, story_id, number, title, body, language, format, kind, actor_id)
                VALUES ('bench-rev-1-v2', 'bench-story-1', 2, 'Article corrigé 1', '[{"type":"paragraph","text":"Corrigé."}]', 'en', 'brief', 'reporting', 'bench-seed');
                INSERT INTO news.publication_events(story_id, revision_id, action, public_reason, actor_id)
                VALUES ('bench-story-1', 'bench-rev-1-v2', 'corrected', 'Correction mesurée', 'bench-seed');
                UPDATE news.stories SET current_revision_id='bench-rev-1-v2', published_revision_id='bench-rev-1-v2' WHERE id='bench-story-1';
                """
                subprocess.run(
                    DOCKER + ["exec", "-i", container, "psql", "-U", "postgres", "-d", db, "-v", "ON_ERROR_STOP=1"],
                    input=correct_sql.encode(),
                    check=True,
                    capture_output=True,
                )
                req_after = Request(f"{base}/story/bench-story-1", headers={"If-None-Match": etag_v1})
                with opener.open(req_after, timeout=5) as r:
                    assert r.status == 200
                    etag_v2 = r.headers.get("ETag")
                    assert etag_v2 != etag_v1, "ETag must change after correction"
                    assert "Article corrigé 1" in r.read().decode()

                # Concurrent reader load test (16 workers x 10 requests = 160 requests).
                def worker_req(idx):
                    path = routes[idx % len(routes)][1]
                    t0 = time.perf_counter()
                    with opener.open(base + path, timeout=10) as r:
                        assert r.status == 200
                        _ = r.read()
                    return (time.perf_counter() - t0) * 1000.0

                t_conc = time.perf_counter()
                with concurrent.futures.ThreadPoolExecutor(max_workers=16) as pool:
                    conc_samples = list(pool.map(worker_req, range(160)))
                conc_wall = time.perf_counter() - t_conc

                # Capture EXPLAIN ANALYZE on indexed search query.
                explain = run(
                    "exec", container, "psql", "-U", "bench_reader", "-d", db, "-Atc",
                    "EXPLAIN (ANALYZE, BUFFERS) SELECT id FROM news.public_stories WHERE search_vector @@ websearch_to_tsquery('pg_catalog.french', 'ferroviaire') LIMIT 21",
                ).stdout.decode().strip()

                report = {
                    "corpus": {
                        "editions": 60,
                        "published_stories": 300,
                        "translations": 225,
                        "threads": 20,
                        "source_articles": 300,
                    },
                    "platform": {
                        "os": platform.platform(),
                        "cpu_count": os.cpu_count(),
                    },
                    "routes": results,
                    "concurrent_16w_160req": {
                        "wall_seconds": round(conc_wall, 3),
                        "req_per_sec": round(160.0 / conc_wall, 1),
                        "p50_ms": percentile(conc_samples, 50),
                        "p95_ms": percentile(conc_samples, 95),
                        "max_ms": round(max(conc_samples), 2),
                    },
                    "etag_invalidation_on_correction": "passed",
                    "healthcheck_cli_web_and_worker": "passed",
                    "search_explain_lines": explain.splitlines()[:8],
                }
                print(json.dumps(report, indent=2))
            finally:
                proc.terminate()
                try:
                    proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    proc.kill()
    finally:
        subprocess.run(DOCKER + ["rm", "-f", container], capture_output=True)


if __name__ == "__main__":
    main()
