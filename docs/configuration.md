# Configuration

Environment variables (the PHP names work too where noted):

| Variable | Default | |
|---|---|---|
| `ELASTICSEARCH_HOST` / `ELASTICSEARCH_PORT` | `localhost` / 9200 | one node |
| `ELASTICSEARCH_HOSTS` | | comma list of URLs (`https://user:pass@host:9200/path`) |
| `ELASTICSEARCH_API_KEY` | | `Authorization: ApiKey` for nodes without credentials |
| `ELASTICSEARCH_TIMEOUT` / `ELASTICSEARCH_CONNECT_TIMEOUT` | 15 / 2 | seconds |
| `ELASTICSEARCH_RETRIES` | 3 | attempts on 429/503 (1 = none) |
| `ELASTICSEARCH_UPDATE_MAPPING` (`SCOUT_ELASTIC_UPDATE_MAPPING`) | true | put the mapping once per process before writes |
| `ELASTICSEARCH_INDEXER` (`SCOUT_ELASTIC_INDEXER`) | bulk | `single` or `bulk` |
| `ELASTICSEARCH_DOCUMENT_REFRESH` (`SCOUT_ELASTIC_DOCUMENT_REFRESH`) | none | `true` or `wait_for` |
| `ELASTICSEARCH_SOFT_DELETE` (`SCOUT_SOFT_DELETE`) | false | add `__soft_deleted` and filter on it |
| `ELASTICSEARCH_USE_TYPES` | false | send the mapping type in paths |
| `ELASTICSEARCH_QUERY_MODE` | query_string | or `simple_query_string` |

`ElasticsearchConfig` also has `dead_window` (30 s a failed node is skipped), `bulk_documents` (1000), `bulk_bytes`,
`indexes` and `rules`. See the struct docs.
