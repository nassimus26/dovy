// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// The web service of bench/web in Java: Vert.x and its PostgreSQL client,
// which sends the statements that wait together. One event loop for each
// processor core, with connections of its own.

import io.vertx.core.AbstractVerticle;
import io.vertx.core.DeploymentOptions;
import io.vertx.core.Future;
import io.vertx.core.Promise;
import io.vertx.core.Vertx;
import io.vertx.core.VertxOptions;
import io.vertx.core.http.HttpServerRequest;
import io.vertx.core.json.JsonArray;
import io.vertx.core.json.JsonObject;
import io.vertx.pgclient.PgConnectOptions;
import io.vertx.pgclient.PgConnection;
import io.vertx.sqlclient.PreparedQuery;
import io.vertx.sqlclient.Row;
import io.vertx.sqlclient.RowSet;
import io.vertx.sqlclient.Tuple;
import java.util.ArrayList;
import java.util.List;
import java.util.concurrent.ThreadLocalRandom;

public final class Main extends AbstractVerticle {
    static final int ROWS = 10000, CONNECTIONS = 8;
    static final String READ = "select id, random_number from world where id = $1";
    static final String WRITE =
        "update world set random_number = w.n from unnest($1::int[], $2::int[]) w(id, n) where world.id = w.id";

    record World(int id, int randomNumber) {
        JsonObject json() { return new JsonObject().put("id", id).put("randomNumber", randomNumber); }
    }

    record Connection(PreparedQuery<RowSet<Row>> read, PreparedQuery<RowSet<Row>> write) {
        static Future<Connection> open(Vertx vertx) {
            var options = new PgConnectOptions().setHost("127.0.0.1").setPort(Integer.parseInt(System.getenv("DB_PORT")))
                .setUser("bench").setDatabase("bench").setPassword("bench").setCachePreparedStatements(true).setPipeliningLimit(1024);
            return PgConnection.connect(vertx, options).compose(c ->
                c.prepare(READ).compose(read -> c.prepare(WRITE).map(write -> new Connection(read.query(), write.query()))));
        }

        Future<World> find(int id) {
            return read.execute(Tuple.of(id)).map(rows -> {
                var row = rows.iterator().next();
                return new World(row.getInteger(0), row.getInteger(1));
            });
        }

        // Every statement is sent before the first answer is awaited.
        Future<List<World>> findAll(Integer[] ids) {
            var found = new ArrayList<Future<World>>(ids.length);
            for (int id : ids) found.add(find(id));
            return Future.all(found).map(all -> all.<World>list());
        }

        // Reads the rows, gives each a new number, and writes them in one
        // statement.
        Future<List<World>> change(Integer[] ids) {
            return findAll(ids).compose(found -> {
                var numbers = new Integer[ids.length];
                var changed = new ArrayList<World>(ids.length);
                for (int i = 0; i < ids.length; i++) {
                    numbers[i] = randomId();
                    changed.add(new World(found.get(i).id, numbers[i]));
                }
                return write.execute(Tuple.of((Object) ids, (Object) numbers)).map(done -> changed);
            });
        }
    }

    private List<Connection> connections;
    private int next;

    static int randomId() { return ThreadLocalRandom.current().nextInt(ROWS) + 1; }

    static int wanted(HttpServerRequest request) {
        try {
            return Math.clamp(Integer.parseInt(request.getParam("n", "1")), 1, 500);
        } catch (NumberFormatException e) {
            return 1;
        }
    }

    static Integer[] randomIds(int n, boolean distinct) {
        var ids = ThreadLocalRandom.current().ints(1, ROWS + 1);
        return (distinct ? ids.distinct().limit(n).sorted() : ids.limit(n)).boxed().toArray(Integer[]::new);
    }

    static JsonArray json(List<World> worlds) {
        var array = new ArrayList<JsonObject>(worlds.size());
        for (var w : worlds) array.add(w.json());
        return new JsonArray(array);
    }

    static void send(HttpServerRequest request, io.vertx.core.buffer.Buffer body) {
        request.response().putHeader("Content-Type", "application/json").end(body);
    }

    static void fail(HttpServerRequest request, Throwable why) {
        request.response().setStatusCode(500).end(String.valueOf(why.getMessage()));
    }

    Connection connection() { return connections.get(next++ % CONNECTIONS); }

    void handle(HttpServerRequest request) {
        switch (request.path()) {
            case "/json" -> send(request, new JsonObject().put("message", "Hello, World!").toBuffer());
            case "/db" -> connection().find(randomId())
                .onSuccess(w -> send(request, w.json().toBuffer())).onFailure(e -> fail(request, e));
            case "/queries" -> connection().findAll(randomIds(wanted(request), false))
                .onSuccess(all -> send(request, json(all).toBuffer())).onFailure(e -> fail(request, e));
            case "/updates" -> connection().change(randomIds(wanted(request), true))
                .onSuccess(all -> send(request, json(all).toBuffer())).onFailure(e -> fail(request, e));
            default -> request.response().setStatusCode(404).end();
        }
    }

    @Override
    public void start(Promise<Void> started) {
        var opening = new ArrayList<Future<Connection>>();
        for (int i = 0; i < CONNECTIONS; i++) opening.add(Connection.open(vertx));
        Future.all(opening).compose(all -> {
            connections = all.list();
            return vertx.createHttpServer().requestHandler(this::handle).listen(Integer.parseInt(System.getenv("PORT")), "127.0.0.1");
        }).<Void>mapEmpty().onComplete(started);
    }

    public static void main(String[] args) {
        int cores = Runtime.getRuntime().availableProcessors();
        Vertx.vertx(new VertxOptions().setEventLoopPoolSize(cores).setPreferNativeTransport(true))
            .deployVerticle(Main::new, new DeploymentOptions().setInstances(cores))
            .onFailure(e -> {
                e.printStackTrace();
                System.exit(1);
            });
    }
}
