<?php
// Step 1: the PHP application creates its migratable index and indexes three articles.
require __DIR__ . '/bootstrap.php';
boot();

foreach ([
    ['elastic:create-index', ['index-configurator' => PhpArticleIndex::class]],
    ['elastic:update-mapping', ['model' => PhpArticle::class]],
] as [$command, $arguments]) {
    if (Artisan::call($command, $arguments) !== 0) {
        fwrite(STDERR, "$command failed: " . Artisan::output() . "\n");
        exit(1);
    }
}
foreach ([
    ['title' => 'Rust for web developers', 'rank' => 30, 'category' => 'programming', 'published' => true],
    ['title' => 'Áo thun nam Việt Nam', 'rank' => 20, 'category' => 'fashion', 'published' => true],
    ['title' => 'Rust drafts', 'rank' => 5, 'category' => 'programming', 'published' => false],
] as $row) {
    PhpArticle::create($row);
}
echo "seeded " . PhpArticle::count() . " articles into " . INDEX . "\n";
