# Testing

Everything runs in Docker against a real Elasticsearch (never a shared one). Always pass the project name.

```sh
docker volume create lr-cargo-registry   # once; shared by the Laravel for Rust crates, never removed here
docker compose -p lse-test -f docker-compose.test.yml run --rm tests            # whole suite on ES 7.17
docker compose -p lse-test -f docker-compose.test.yml stop es
docker compose -p lse-test -f docker-compose.test.yml --profile es8 up -d --wait es8
docker compose -p lse-test -f docker-compose.test.yml run --rm --no-deps -e ELASTICSEARCH_TEST_URL=http://es8:9200 tests
tests/php/run.sh                                                                  # PHP interop (upstream 4.3.0)
docker compose -p lse-test -f docker-compose.test.yml down -v
```

Do not run `es` and `es8` together on an 8 GB VM (OOM). Files: `parity_*.rs` (PHP tests), `live_engine.rs`,
`client_resilience.rs` (HTTP fake), `php_interop.rs` (ignored; run by `tests/php/run.sh`).
