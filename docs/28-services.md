import dovy.config
import dovy.config.{Sources}
import dovy.sql
import dovy.sql.{Crud, Database, Migration}

// Configuration: what Spring's @ConfigurationProperties does.
@Prefix("SHOP")
value ShopConfig(pub databaseUrl: String = "memory", @Range(1..100) pub pageSize: Int = 20)

// An entity and its repository: what JPA, Hibernate and Spring Data do.
@Table("customers")
value Customer(@Id(generated = true) pub id: Int, pub name: String, pub email: String, pub vip: Bool = false)

@Repository
trait CustomerRepo : Crud<Customer, Int> {
    fun findByVipTrueOrderByName(): Result<List<Customer>>
    fun countByVip(vip: Bool): Result<Int>
}

// A DTO and its mapper: what MapStruct does.
value CustomerView(pub id: Int, pub label: String)

@Mapper
trait CustomerMapper {
    @Map("label = labelOf()")
    fun toView(c: Customer): CustomerView

    fun labelOf(c: Customer): String = "${c.name} <${c.email}>"
}

// A service wired by the compiler: what Spring's dependency injection does.
@Component
class CustomerService(repo: any CustomerRepo, mapper: any CustomerMapper, settings: ShopConfig) {
    pub fun register(name: String, email: String, vip: Bool): Result<CustomerView> {
        let saved = repo.insert(Customer(0, name, email, vip))?
        return Ok(mapper.toView(saved))
    }

    pub fun vips(): Result<List<CustomerView>> {
        let found = repo.findByVipTrueOrderByName()?
        return Ok(found.take(settings.pageSize).map { mapper.toView(it) })
    }
}

@Provides
fun settings(): Result<ShopConfig> {
    let loaded = config.load<ShopConfig>(Sources(env = ["SHOP_PAGE_SIZE": "10"], args = []))?
    return Ok(loaded)
}

@Provides
fun database(): Result<Database> {
    let db = sql.memory()
    db.apply([Migration("0001.sql", "create table customers (id integer primary key, name text not null, email text not null, vip boolean not null)")])?
    return Ok(db)
}

@Provides
fun customers(db: Database): any CustomerRepo = CustomerRepoImpl(db)

fun main(): Result<Unit> {
    let service = wire<CustomerService>()?
    print(service.register("Ada", "ada@example.org", true)?)
    _ = service.register("Bob", "bob@example.org", false)?
    _ = service.register("Alan", "alan@example.org", true)?
    let vips = service.vips()?
    print(vips.map { it.label })
    return Ok(())
}
```

```text
CustomerView(id=1, label=Ada <ada@example.org>)
[Ada <ada@example.org>, Alan <alan@example.org>]
```

`CustomerRepoImpl` and `CustomerMapperImpl` are written by the compiler. `findByVipTrueOrderByName` is read from its name as Spring Data reads it, and checked against `Customer`'s fields. `wire<CustomerService>()` builds the service and everything it needs, and refuses to compile when something is missing.

## What replaces what

| In a Java service | In Dovy | Guide |
|---|---|---|
| Spring Boot `@ConfigurationProperties`, `application.yml`, profiles | `config.load<T>()`: files of the active profile, `.env`, environment, command line; `application.yml` read as it is | [Configuration](11-application-services.md#configuration) |
| Spring `@Component`, `@Service`, `@Bean`, `@Autowired` | `@Component`, `@Provides`, `wire<T>()`, checked at compile time | [Dependency injection](11-application-services.md#dependency-injection) |
| Hibernate / JPA `@Entity`, `@Id`, `@Version`, relations | `@Table`, `@Id`, `@Version`, `@HasMany`, `@BelongsTo`, soft deletes, tenants | [Relations and optimistic locking](12-data-and-repositories.md#relations-and-optimistic-locking) |
| Spring Data `JpaRepository`, derived queries, `@Query` | `@Repository` traits over `Crud<T, K>`, methods derived from their names, `@Query` checked against parameters | [Repositories](12-data-and-repositories.md#repositories) |
| `@Transactional`, propagation, read-only | `@Transactional`, `Propagation.Nested`, `readOnly = true` | [Transactions](12-data-and-repositories.md#transactions) |
| Spring AOP, AspectJ, `@Aspect` and `@Around` | Wrapping annotations on a function or a whole class, and composed annotations such as `annotation Service = [Component, Transactional, Timed]` | [Aspects](11-application-services.md#aspects) |
| Flyway, Liquibase | `migrations/` applied in order, checked | [Database schema versioning](30-database-schema-versioning.md) |
| MapStruct `@Mapper`, `@Mapping` | `@Mapper`, `@Map`, `@Ignore`, `@Target`; a forgotten field is a compile error | [Mapping to DTOs](12-data-and-repositories.md#mapping-to-dtos) |
| Jackson | `json.encode`, `json.decode<T>`, `@Name`, `@Naming(Snake)`, `@Strict`; YAML, TOML, XML, CSV | [Serialization](11-application-services.md#serialization-json-yaml-toml-xml-csv) |
| Bean Validation `@NotNull`, `@Size`, `@Pattern` | `@Length`, `@Range`, `@Pattern` and checks of your own, run on every decoded body | [Validation](11-application-services.md#validation) |
| Spring MVC `@RestController`, `@GetMapping`, Feign clients | `@Controller`, `@Get`, `@Post`, `@Body`, `@Query`; `@HttpClient` traits | [Controllers](10-web-services.md#controllers) |
| Resilience4j retry, circuit breaker, rate limiter | `@Retry`, `Breaker`, `RateLimiter`, `Bulkhead`, timeouts | [Resilience](11-application-services.md#resilience) |
| `@Scheduled`, application events, `@Cacheable` | A `Scheduler` with cron expressions, `@On` events (after commit or before), `Cache`, `cache.memoize` and `@Cached` | [Scheduling](11-application-services.md#scheduling), [Events](11-application-services.md#events), [Caches](11-application-services.md#caches) |
| Airflow | Dovy-Flow's flows: steps that wait for each other, retries, past dates, a history and web pages, in your own database | [Flows](../products/flow/flow/docs/flows.md) |
| Quartz with a job store, JobRunr | Dovy-Flow (`dovyflow`) on Dovy-DB: `@Job`, added in the caller's transaction, with leases, retries and schedules | [Background jobs](../products/flow/flow/docs/jobs.md) |
| Spring Batch's chunks, restart and skip | The `batch` package: `Job(...).chunks(...)`, a transaction per chunk, restart from the last one | [Batch jobs](11-application-services.md#batch-jobs) |
| A transactional outbox, Debezium's outbox router | The `outbox` package: `outbox.add` in the transaction, a `Relay` that sends | [The outbox](11-application-services.md#the-outbox-messages-sent-with-a-change) |
| Spring Data Redis for sessions and locks kept beside a database | The `kv` package: typed keys and values with expiry, in your SQL database | [Keys and values](11-application-services.md#keys-and-values-in-your-database) |
| Spring Data Neo4j, or a vector, geographic or time-series store beside the database | The `vector`, `geo`, `graph` and `timeseries` packages, in your SQL database | [Vectors, places, graphs and time series](11-application-services.md#vectors-places-graphs-and-time-series-in-your-database) |
| Togglz, FF4J, Spring Cloud feature flags | The `flags` package: an enum of features, switched by the configuration | [Feature flags](11-application-services.md#feature-flags) |
| Spring Cloud Gateway | The `gateway` package | [An API gateway](10-web-services.md#an-api-gateway) |
| Spring HATEOAS | The `hypermedia` package | [Links in responses](10-web-services.md#links-in-responses) |
| Spring AI's MCP server, `@McpTool` | The `mcp` package: `@Tool` on a method of a service | [Tools for AI agents](10-web-services.md#tools-for-ai-agents) |
| Spring Modulith, ArchUnit | `[modules]` in `dovy.toml`, checked by the compiler, and events between modules | [Modules](03-building-by-module.md#modules-that-keep-their-distance) |
| Spring Session, a cache table | Tables whose rows expire in Dovy-DB, or Dovy-Cache | [Rows that expire](../products/db/docs/queues-expiry-counters.md#rows-that-expire) |
| Micrometer, SLF4J, OpenTelemetry | Metrics in Prometheus' format, structured logs, traces | [Logs, metrics and traces](11-application-services.md#logs-metrics-and-traces) |
| Spring Boot tests, Testcontainers, mocks | `test` blocks with an in-memory database, a virtual clock, fake HTTP and disks | [Testing](14-testing.md#services-databases-and-clusters) |

## What is different

- **Compile time, not run time.** Repositories, mappers, controllers, serializers and the wiring are code the compiler writes from your declarations; there is no classpath scanning, no proxy, no reflection, and nothing to warm up.
- **Values, not managed entities.** An entity is a `value`: what you read is a copy, and a change is saved by `update` or `save`. There is no session that tracks objects, so no lazy-loading exception and no surprise query; relations are loaded when you ask for them.
- **Errors are results.** A repository method returns a `Result`; a transaction rolls back on `Err`, not on an exception.
- **One program.** The service builds into one executable that starts in milliseconds and runs on an empty container image ([Container images](25-container-images.md)).

Moving an existing Java service: the Dovy service can take over its database as it is (PostgreSQL, MySQL, or Dovy-DB, which speaks PostgreSQL's protocol) and its `application.yml`, endpoint by endpoint. Calling Java libraries from Dovy is planned ([Interoperability](15-interoperability.md)).
