#!/usr/bin/env bash
# Interop test: the real PHP driver (babenkoivan/scout-elasticsearch-driver 4.3.0) and the Rust crate share one index.
#   1. PHP creates the migratable index (alias + `_write` alias, `folding` analyzer) and indexes documents.
#   2. Rust (tests/php_interop.rs, ignored by default) searches and filters them and writes one more document.
#   3. PHP searches for the document Rust wrote.
# Run from the crate root: tests/php/run.sh
set -euo pipefail
cd "$(dirname "$0")/../.."
# 4.3.0 needs laravel/scout ^7|^8 and elasticsearch/elasticsearch <= 7.11, so the fixture is Laravel 8 on PHP 8.0.
compose=(docker compose -p lse-test -f docker-compose.test.yml)
# Dependencies are installed by the composer image (PHP 8.0 is pinned as the platform in composer.json): the
# php:8.0-cli image is Debian 11, whose apt mirrors no longer serve packages. Scripts then run on php:8.0-cli.
composer=(docker run --rm -v "$PWD/tests/php:/src:ro" -v lse-php-vendor-l8:/vendor-cache composer:2 sh -euc)
php=(docker run --rm --network lse-test_default -e ELASTICSEARCH_TEST_URL=http://es:9200
     -v "$PWD/tests/php:/src:ro" -v lse-php-vendor-l8:/vendor-cache php:8.0-cli bash -euc)

"${compose[@]}" up -d --wait es
# Dependencies once, in a named volume (never in the repo); the fixture is copied to a work dir each run.
"${composer[@]}" '
  mkdir -p /app && cp -r /src/. /app/ && cd /app
  if [ -d /vendor-cache/vendor ]; then cp -r /vendor-cache/vendor /app/vendor; fi
  composer install --no-interaction --quiet --no-progress
  rm -rf /vendor-cache/vendor && cp -r /app/vendor /vendor-cache/vendor'
"${php[@]}" '
  mkdir -p /app && cp -r /src/. /app/ && cp -r /vendor-cache/vendor /app/vendor && cd /app
  curl -s -X DELETE "http://es:9200/lse_interop_php_articles*" >/dev/null || true
  php seed.php'
"${compose[@]}" run --rm --entrypoint /bin/bash tests -euc 'cargo test --test php_interop -- --ignored --nocapture'
"${php[@]}" '
  mkdir -p /app && cp -r /src/. /app/ && cp -r /vendor-cache/vendor /app/vendor && cd /app
  php verify.php'
