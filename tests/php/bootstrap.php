<?php
// A minimal Laravel 8 application with Scout 8 and the upstream `elastic` driver (4.3.0), on in-memory SQLite.

use Illuminate\Database\Eloquent\Model;
use Illuminate\Support\Facades\Schema;
use Laravel\Scout\Searchable;
use Orchestra\Testbench\Foundation\Application as Testbench;
use ScoutElastic\IndexConfigurator;
use ScoutElastic\Migratable;
use ScoutElastic\Searchable as ElasticSearchable;

require __DIR__ . '/vendor/autoload.php';

const INDEX = 'lse_interop_php_articles';

class PhpArticleIndex extends IndexConfigurator
{
    use Migratable;

    protected $name = INDEX;

    protected $settings = [
        'analysis' => [
            'analyzer' => [
                'folding' => ['type' => 'custom', 'tokenizer' => 'standard', 'filter' => ['lowercase', 'asciifolding']],
            ],
        ],
    ];
}

class PhpArticle extends Model
{
    use ElasticSearchable;

    protected $table = 'php_articles';
    protected $guarded = [];
    public $timestamps = false;
    protected $indexConfigurator = PhpArticleIndex::class;
    protected $searchRules = [];
    protected $mapping = [
        'properties' => [
            'title' => ['type' => 'text', 'analyzer' => 'folding'],
            'rank' => ['type' => 'integer'],
            'category' => ['type' => 'keyword'],
            'published' => ['type' => 'boolean'],
        ],
    ];

    public function toSearchableArray(): array
    {
        return $this->only(['title', 'rank', 'category', 'published']);
    }
}

function boot(): void
{
    $es = getenv('ELASTICSEARCH_TEST_URL') ?: 'http://es:9200';
    $app = Testbench::create(__DIR__ . '/vendor/orchestra/testbench-core/laravel', null, ['extra' => ['providers' => [
        Laravel\Scout\ScoutServiceProvider::class,
        ScoutElastic\ScoutElasticServiceProvider::class,
    ]]]);
    // Everything below is read lazily (the engine and the client are built on first use), so setting it now is early enough.
    $app['config']->set('database.default', 'sqlite');
    $app['config']->set('database.connections.sqlite', ['driver' => 'sqlite', 'database' => ':memory:']);
    $app['config']->set('scout.driver', 'elastic');
    $app['config']->set('scout.queue', false);
    $app['config']->set('scout_elastic.client.hosts', [parse_url($es, PHP_URL_HOST) . ':' . parse_url($es, PHP_URL_PORT)]);
    $app['config']->set('scout_elastic.update_mapping', true);
    $app['config']->set('scout_elastic.indexer', 'single');
    $app['config']->set('scout_elastic.document_refresh', 'true');
    Schema::create('php_articles', function ($table) {
        $table->id();
        $table->string('title');
        $table->integer('rank');
        $table->string('category');
        $table->boolean('published');
    });
}
