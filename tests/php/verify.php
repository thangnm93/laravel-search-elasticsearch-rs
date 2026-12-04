<?php
// Step 3: the PHP application reads what the Rust crate wrote to the same index.
require __DIR__ . '/bootstrap.php';
boot();

// The driver's own client (`ElasticClient`, configured by `scout_elastic.client`), so the check reads the raw document.
$raw = ScoutElastic\Facades\ElasticClient::search([
    'index' => INDEX,
    'body' => ['query' => ['query_string' => ['query' => 'fromrust', 'fields' => ['title']]]],
]);
$titles = array_map(fn ($hit) => $hit['_source']['title'], $raw['hits']['hits']);
if ($titles !== ['Written fromrust by the Rust crate']) {
    fwrite(STDERR, 'PHP did not find the Rust-written document: ' . json_encode($raw) . "\n");
    exit(1);
}
$hit = $raw['hits']['hits'][0];
if ($hit['_source']['rank'] !== 99 || $hit['_id'] !== '100') {
    fwrite(STDERR, 'unexpected document: ' . json_encode($hit) . "\n");
    exit(1);
}
echo "PHP read the Rust-written document: ok\n";
