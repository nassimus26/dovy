// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The web service of bench/web in C#: ASP.NET Core's Kestrel, and Npgsql with
// its pool. Statements of one request travel together, in one batch.

using System.Text.Json;
using System.Text.Json.Serialization;
using Npgsql;

const int Rows = 10000;
const string Read = "select id, random_number from world where id = $1";
const string Write = "update world set random_number = w.n from unnest($1::int[], $2::int[]) w(id, n) where world.id = w.id";

var builder = WebApplication.CreateSlimBuilder(args);
builder.Logging.ClearProviders();
builder.WebHost.ConfigureKestrel(o => o.ListenLocalhost(int.Parse(Environment.GetEnvironmentVariable("PORT") ?? "8080")));
builder.Services.ConfigureHttpJsonOptions(o => o.SerializerOptions.TypeInfoResolverChain.Insert(0, Shapes.Default));
await using var source = new NpgsqlSlimDataSourceBuilder(
    $"Host=127.0.0.1;Port={Environment.GetEnvironmentVariable("DB_PORT")};Username=bench;Database=bench;SSL Mode=Disable;" +
    "Maximum Pool Size=32;Max Auto Prepare=8;Auto Prepare Min Usages=1;No Reset On Close=true").EnableArrays().Build();
var app = builder.Build();

app.MapGet("/json", () => new Greeting("Hello, World!"));
app.MapGet("/db", () => Find(RandomId()));
app.MapGet("/queries", (string? n) => FindAll(RandomIds(Wanted(n), false)));
app.MapGet("/updates", (string? n) => Change(RandomIds(Wanted(n), true)));
app.Run();

static int RandomId() => Random.Shared.Next(1, Rows + 1);

static int Wanted(string? n) => int.TryParse(n, out int count) ? Math.Clamp(count, 1, 500) : 1;

static int[] RandomIds(int n, bool distinct)
{
    var ids = new int[n];
    for (int i = 0; i < n; i++)
    {
        do ids[i] = RandomId();
        while (distinct && ids.AsSpan(0, i).Contains(ids[i]));
    }
    if (distinct) Array.Sort(ids);
    return ids;
}

async Task<World> Find(int id)
{
    await using var connection = await source.OpenConnectionAsync();
    await using var command = new NpgsqlCommand(Read, connection) { Parameters = { new NpgsqlParameter<int> { TypedValue = id } } };
    await using var reader = await command.ExecuteReaderAsync();
    await reader.ReadAsync();
    return new World(reader.GetInt32(0), reader.GetInt32(1));
}

async Task<World[]> ReadAll(NpgsqlConnection connection, int[] ids)
{
    await using var batch = new NpgsqlBatch(connection);
    foreach (int id in ids)
    {
        batch.BatchCommands.Add(new NpgsqlBatchCommand(Read) { Parameters = { new NpgsqlParameter<int> { TypedValue = id } } });
    }
    var found = new World[ids.Length];
    await using var reader = await batch.ExecuteReaderAsync();
    for (int i = 0; i < found.Length; i++)
    {
        await reader.ReadAsync();
        found[i] = new World(reader.GetInt32(0), reader.GetInt32(1));
        await reader.NextResultAsync();
    }
    return found;
}

async Task<World[]> FindAll(int[] ids)
{
    await using var connection = await source.OpenConnectionAsync();
    return await ReadAll(connection, ids);
}

// Reads the rows, gives each a new number, and writes them in one statement.
async Task<World[]> Change(int[] ids)
{
    await using var connection = await source.OpenConnectionAsync();
    var found = await ReadAll(connection, ids);
    var numbers = new int[ids.Length];
    for (int i = 0; i < found.Length; i++) found[i] = found[i] with { RandomNumber = numbers[i] = RandomId() };
    await using var command = new NpgsqlCommand(Write, connection)
    {
        Parameters = { new NpgsqlParameter<int[]> { TypedValue = ids }, new NpgsqlParameter<int[]> { TypedValue = numbers } },
    };
    await command.ExecuteNonQueryAsync();
    return found;
}

readonly record struct Greeting(string Message);

readonly record struct World(int Id, int RandomNumber);

[JsonSourceGenerationOptions(PropertyNamingPolicy = JsonKnownNamingPolicy.CamelCase)]
[JsonSerializable(typeof(Greeting))]
[JsonSerializable(typeof(World))]
[JsonSerializable(typeof(World[]))]
partial class Shapes : JsonSerializerContext;
