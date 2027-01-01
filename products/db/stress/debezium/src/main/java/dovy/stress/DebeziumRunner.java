// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dovy.stress;

import io.debezium.engine.ChangeEvent;
import io.debezium.engine.DebeziumEngine;
import io.debezium.engine.format.Json;
import java.util.Properties;
import java.util.concurrent.Executors;

// Debezium's PostgreSQL connector against a server, until killed. Prints
// "READY", then one line per change event ("EVENT", key and value as JSON,
// tab separated) and "TICK" twice a second, so its reader never waits for
// long. Arguments: host port user password publication table slot
// offsetsFile.
public final class DebeziumRunner {
    public static void main(String[] a) throws Exception {
        Properties p = new Properties();
        p.setProperty("name", "dovy-stress");
        p.setProperty("connector.class", "io.debezium.connector.postgresql.PostgresConnector");
        p.setProperty("offset.storage", "org.apache.kafka.connect.storage.FileOffsetBackingStore");
        p.setProperty("offset.storage.file.filename", a[7]);
        p.setProperty("offset.flush.interval.ms", "100");
        p.setProperty("database.hostname", a[0]);
        p.setProperty("database.port", a[1]);
        p.setProperty("database.user", a[2]);
        p.setProperty("database.password", a[3]);
        p.setProperty("database.dbname", "app");
        p.setProperty("topic.prefix", "dovy");
        p.setProperty("plugin.name", "pgoutput");
        p.setProperty("publication.name", a[4]);
        p.setProperty("publication.autocreate.mode", "disabled");
        p.setProperty("slot.name", a[6]);
        p.setProperty("table.include.list", "public." + a[5]);
        p.setProperty("key.converter.schemas.enable", "false");
        p.setProperty("value.converter.schemas.enable", "false");
        Object out = new Object();
        DebeziumEngine<ChangeEvent<String, String>> engine = DebeziumEngine.create(Json.class)
            .using(p)
            .notifying(r -> {
                synchronized (out) {
                    System.out.println("EVENT\t" + r.key() + "\t" + r.value());
                    System.out.flush();
                }
            })
            .using((ok, message, error) -> {
                synchronized (out) {
                    System.out.println("DONE\t" + ok + "\t" + message.replace('\n', ' '));
                    System.out.flush();
                }
            })
            .build();
        Executors.newSingleThreadExecutor().execute(engine);
        System.out.println("READY");
        System.out.flush();
        while (true) {
            Thread.sleep(500);
            synchronized (out) {
                System.out.println("TICK");
                System.out.flush();
            }
        }
    }
}
