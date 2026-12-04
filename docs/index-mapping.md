# Index mapping

`search:index` creates the index with `dynamic: false` and a mapping from the model's marks:

| Mark | Mapping |
|---|---|
| text field (`String`, `text`) | `text`; with `filterable`/`sortable` also a `keyword` sub-field (`ignore_above: 256`) |
| integer / float / bool | `long` / `double` / `boolean` |
| timestamp / date | `date`, `epoch_second` |
| other (ids) | `keyword` |

With `soft_delete`, `__soft_deleted` is an `integer`. `IndexOptions::settings` (analyzers, shards) and `.mapping` replace
or extend the derived parts; `FieldOptions::mapping` replaces one field. Running `search:index` again updates settings
(close, put, open) and the mapping; a conflicting field change is Elasticsearch's own error.
