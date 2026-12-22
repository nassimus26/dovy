// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// Checks that the shell's compiled classes use Android's public API only.
// Every class, field and method of the framework they name (each
// Class, Fieldref, Methodref and InterfaceMethodref of their constant
// pools) must be found, public or protected, in the public API stubs of
// Android 4.1 (API 16, `com.google.android:android:4.1.1.4` on Maven
// Central, made from the SDK's android.jar), or else be listed in
// api-since-17.txt with the API level that added it; a listed entry must
// exist, public or protected, in the framework jar (Robolectric's
// android-all) and carry neither `@SystemApi` nor `@TestApi` there.
// `com.android.internal`, and a framework class named in a string (as
// reflection would), are refused.
//
//   java PublicApiCheck.java CLASSES_DIR STUBS_JAR FRAMEWORK_JAR LIST [--other]
//
// `--other` checks classes that are not the shell's, so it does not ask
// that each listed entry be used.

import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.IOException;
import java.io.InputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.HashMap;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeSet;
import java.util.stream.Stream;
import java.util.zip.ZipFile;

public class PublicApiCheck {
    /// A class file's own name, its supertypes, its members (name plus
    /// descriptor, to their access flags and hidden marks), and what its
    /// constant pool names.
    static final class Info {
        String name;
        int access;
        boolean hidden;
        String superName;
        List<String> interfaces = new ArrayList<>();
        Map<String, Integer> fields = new HashMap<>();
        Map<String, Integer> methods = new HashMap<>();
        Map<String, Boolean> hiddenMembers = new HashMap<>();
        List<String[]> refs = new ArrayList<>();
        List<String> strings = new ArrayList<>();
    }

    static final int PUBLIC = 0x0001, PROTECTED = 0x0004;

    static Info parse(byte[] bytes) throws IOException {
        DataInputStream in = new DataInputStream(new java.io.ByteArrayInputStream(bytes));
        if (in.readInt() != 0xCAFEBABE) {
            throw new IOException("not a class file");
        }
        in.readUnsignedShort();
        in.readUnsignedShort();
        int count = in.readUnsignedShort();
        Object[] pool = new Object[count];
        int[] tags = new int[count];
        for (int i = 1; i < count; i++) {
            int tag = in.readUnsignedByte();
            tags[i] = tag;
            switch (tag) {
                case 1 -> pool[i] = in.readUTF();
                case 3, 4 -> in.readInt();
                case 5, 6 -> {
                    in.readLong();
                    i++;
                }
                case 7, 8, 16, 19, 20 -> pool[i] = new int[] {in.readUnsignedShort()};
                case 9, 10, 11, 12, 17, 18 -> pool[i] = new int[] {in.readUnsignedShort(), in.readUnsignedShort()};
                case 15 -> {
                    in.readUnsignedByte();
                    in.readUnsignedShort();
                }
                default -> throw new IOException("constant pool tag " + tag);
            }
        }
        Info info = new Info();
        for (int i = 1; i < count; i++) {
            int tag = tags[i];
            if (tag == 7) {
                String n = (String) pool[((int[]) pool[i])[0]];
                info.refs.add(new String[] {"class", n, "", ""});
            } else if (tag == 9 || tag == 10 || tag == 11) {
                int[] r = (int[]) pool[i];
                String owner = (String) pool[((int[]) pool[r[0]])[0]];
                int[] nt = (int[]) pool[r[1]];
                String kind = tag == 9 ? "field" : "method";
                info.refs.add(new String[] {kind, owner, (String) pool[nt[0]], (String) pool[nt[1]]});
            } else if (tag == 8) {
                info.strings.add((String) pool[((int[]) pool[i])[0]]);
            }
        }
        info.access = in.readUnsignedShort();
        info.name = (String) pool[((int[]) pool[in.readUnsignedShort()])[0]];
        int sup = in.readUnsignedShort();
        info.superName = sup == 0 ? null : (String) pool[((int[]) pool[sup])[0]];
        int ni = in.readUnsignedShort();
        for (int i = 0; i < ni; i++) {
            info.interfaces.add((String) pool[((int[]) pool[in.readUnsignedShort()])[0]]);
        }
        for (int pass = 0; pass < 2; pass++) {
            int n = in.readUnsignedShort();
            for (int i = 0; i < n; i++) {
                int access = in.readUnsignedShort();
                String key = pool[in.readUnsignedShort()] + ":" + pool[in.readUnsignedShort()];
                boolean hidden = attributes(in, pool);
                (pass == 0 ? info.fields : info.methods).put(key, access);
                info.hiddenMembers.put(key, hidden);
            }
        }
        info.hidden = attributes(in, pool);
        return info;
    }

    /// Reads attributes, telling whether their annotations hold
    /// `@SystemApi` or `@TestApi`.
    static boolean attributes(DataInputStream in, Object[] pool) throws IOException {
        boolean hidden = false;
        int n = in.readUnsignedShort();
        for (int i = 0; i < n; i++) {
            String name = (String) pool[in.readUnsignedShort()];
            byte[] body = new byte[in.readInt()];
            in.readFully(body);
            if (name.equals("RuntimeInvisibleAnnotations") || name.equals("RuntimeVisibleAnnotations")) {
                DataInputStream a = new DataInputStream(new java.io.ByteArrayInputStream(body));
                int k = a.readUnsignedShort();
                for (int j = 0; j < k; j++) {
                    String type = (String) pool[a.readUnsignedShort()];
                    if (type.equals("Landroid/annotation/SystemApi;") || type.equals("Landroid/annotation/TestApi;")) {
                        hidden = true;
                    }
                    skipPairs(a, pool);
                }
            }
        }
        return hidden;
    }

    static void skipPairs(DataInputStream a, Object[] pool) throws IOException {
        int pairs = a.readUnsignedShort();
        for (int p = 0; p < pairs; p++) {
            a.readUnsignedShort();
            skipValue(a, pool);
        }
    }

    static void skipValue(DataInputStream a, Object[] pool) throws IOException {
        int tag = a.readUnsignedByte();
        switch (tag) {
            case 'e' -> {
                a.readUnsignedShort();
                a.readUnsignedShort();
            }
            case '@' -> {
                a.readUnsignedShort();
                skipPairs(a, pool);
            }
            case '[' -> {
                int k = a.readUnsignedShort();
                for (int i = 0; i < k; i++) {
                    skipValue(a, pool);
                }
            }
            default -> a.readUnsignedShort();
        }
    }

    /// The classes of a jar, read when asked; classes of the JDK, which
    /// framework classes extend, come from the running JDK.
    static final class Jar {
        final ZipFile zip;
        final Map<String, Info> cache = new HashMap<>();

        Jar(String path) throws IOException {
            zip = new ZipFile(path);
        }

        Info get(String name) throws IOException {
            if (cache.containsKey(name)) {
                return cache.get(name);
            }
            Info info = null;
            var e = zip.getEntry(name + ".class");
            if (e != null) {
                try (InputStream s = zip.getInputStream(e)) {
                    info = parse(s.readAllBytes());
                }
            } else if (name.startsWith("java/") || name.startsWith("javax/")) {
                try (InputStream s = ClassLoader.getSystemResourceAsStream(name + ".class")) {
                    if (s != null) {
                        info = parse(s.readAllBytes());
                    }
                }
            }
            cache.put(name, info);
            return info;
        }

        /// The access flags and hidden mark of `kind` `key` in `owner` or
        /// its supertypes, or null.
        Object[] member(String owner, String kind, String key) throws IOException {
            Info c = get(owner);
            if (c == null) {
                return null;
            }
            Integer a = (kind.equals("field") ? c.fields : c.methods).get(key);
            if (a != null) {
                return new Object[] {a, c.hiddenMembers.get(key) || c.hidden, c.name};
            }
            List<String> up = new ArrayList<>(c.interfaces);
            if (c.superName != null) {
                up.add(0, c.superName);
            }
            for (String s : up) {
                Object[] m = member(s, kind, key);
                if (m != null) {
                    return m;
                }
            }
            return null;
        }
    }

    static boolean framework(String owner) {
        return owner.startsWith("android/") || owner.startsWith("dalvik/") || owner.startsWith("com/android/");
    }

    static boolean visible(int access) {
        return (access & (PUBLIC | PROTECTED)) != 0;
    }

    public static void main(String[] args) throws Exception {
        boolean other = args.length == 5 && args[4].equals("--other");
        if (args.length != 4 && !other) {
            System.err.println("usage: java PublicApiCheck.java CLASSES_DIR STUBS_JAR FRAMEWORK_JAR LIST [--other]");
            System.exit(2);
        }
        Jar stubs = new Jar(args[1]);
        Jar all = new Jar(args[2]);
        // The list: `owner` or `owner#name:descriptor`, then the API level.
        Map<String, Integer> listed = new LinkedHashMap<>();
        for (String line : Files.readAllLines(Path.of(args[3]))) {
            String t = line.strip();
            if (t.isEmpty() || t.startsWith("#")) {
                continue;
            }
            String[] parts = t.split("\\s+");
            listed.put(parts[0], Integer.parseInt(parts[1]));
        }
        TreeSet<String> problems = new TreeSet<>();
        TreeSet<String> used = new TreeSet<>();
        int fromStubs = 0;
        List<Path> files;
        try (Stream<Path> s = Files.walk(Path.of(args[0]))) {
            files = s.filter(p -> p.toString().endsWith(".class")).sorted().toList();
        }
        for (Path f : files) {
            Info c = parse(Files.readAllBytes(f));
            for (String s : c.strings) {
                String dotted = s.replace('.', '/');
                if ((dotted.startsWith("android/") || dotted.startsWith("com/android/")) && stubs.get(dotted) == null && all.get(dotted) != null) {
                    problems.add(c.name + " names the framework class " + s + " in a string, as reflection would");
                }
            }
            for (String[] r : c.refs) {
                String owner = r[1];
                while (owner.startsWith("[")) {
                    owner = owner.substring(1);
                }
                if (owner.startsWith("L") && owner.endsWith(";")) {
                    owner = owner.substring(1, owner.length() - 1);
                }
                if (!framework(owner)) {
                    continue;
                }
                if (owner.startsWith("com/android/internal/")) {
                    problems.add(c.name + " uses " + owner + ", which is internal");
                    continue;
                }
                String key = r[0].equals("class") ? owner : owner + "#" + r[2] + ":" + r[3];
                if (r[0].equals("class")) {
                    Info s = stubs.get(owner);
                    if (s != null && visible(s.access)) {
                        fromStubs++;
                        continue;
                    }
                } else {
                    Object[] m = stubs.member(owner, r[0], r[2] + ":" + r[3]);
                    if (m != null && visible((Integer) m[0])) {
                        fromStubs++;
                        continue;
                    }
                }
                // Not in API 16: listed, as itself or by its class.
                Integer level = listed.get(key);
                String entry = key;
                if (level == null && !r[0].equals("class") && listed.containsKey(owner)) {
                    level = listed.get(owner);
                    entry = owner;
                }
                if (level == null) {
                    problems.add(c.name + " uses " + key + ", which is not in the public API of Android 4.1 nor in the list");
                    continue;
                }
                used.add(entry);
                Info oc = all.get(owner);
                if (oc == null) {
                    problems.add(key + " (listed, API " + level + ") is not in the framework jar");
                    continue;
                }
                if (oc.hidden || !visible(oc.access)) {
                    problems.add(owner + " (listed, API " + level + ") is not public, or is @SystemApi or @TestApi, in the framework jar");
                    continue;
                }
                if (!r[0].equals("class")) {
                    Object[] m = all.member(owner, r[0], r[2] + ":" + r[3]);
                    if (m == null) {
                        problems.add(key + " (listed, API " + level + ") is not in the framework jar");
                    } else if (!visible((Integer) m[0]) || (Boolean) m[1]) {
                        problems.add(key + " (listed, API " + level + ") is not public, or is @SystemApi or @TestApi, in the framework jar");
                    }
                }
            }
        }
        for (String k : listed.keySet()) {
            if (!other && !used.contains(k)) {
                problems.add(k + " is listed but the shell does not use it");
            }
        }
        for (String p : problems) {
            System.out.println("PublicApiCheck: " + p);
        }
        if (!problems.isEmpty()) {
            System.exit(1);
        }
        System.out.println("PublicApiCheck: " + files.size() + " classes use Android's public API only: " + fromStubs
            + " uses in the API 16 stubs, " + used.size() + " listed entries from later levels");
    }
}
