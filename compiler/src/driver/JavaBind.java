// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// `import java "org.apache.pdfbox.pdmodel"` (chapter 15.5). This program,
// which both compilers hold, does what needs Java: it finds
// `[java-dependencies]` with all they need in Maven's repositories, reads
// the classes of the imported packages, writes their bindings, each a Dovy
// package over `javabridge`, and the Java side of the bridge; and it makes
// what a program runs with: the bridge's classes for a JVM, a runtime of
// its own for a release, or a library compiled by Native Image.
//
// It is asked with a file of lines, `WORD<tab>VALUE...`, and answers with
// such lines; an error goes to stderr, with status 1.

import java.io.*;
import java.lang.reflect.*;
import java.net.*;
import java.net.Proxy;
import java.net.http.*;
import java.nio.charset.Charset;
import java.nio.charset.StandardCharsets;
import java.nio.file.*;
import java.security.*;
import java.util.*;
import java.util.function.*;
import java.util.jar.*;
import java.util.regex.*;
import java.util.stream.*;
import org.w3c.dom.*;

public final class JavaBind {
    static final class Problem extends RuntimeException {
        Problem(String message) {
            super(message);
        }
    }

    // The request.
    static final Map<String, List<String[]>> ASKED = new HashMap<>();

    static List<String[]> asked(String word) {
        return ASKED.getOrDefault(word, List.of());
    }

    static String one(String word) {
        List<String[]> all = asked(word);
        return all.isEmpty() ? "" : all.get(0)[1];
    }

    static final StringBuilder ANSWER = new StringBuilder();

    static void answer(String... words) {
        ANSWER.append(String.join("\t", words)).append('\n');
    }

    public static void main(String[] args) throws Exception {
        try {
            for (String line : Files.readAllLines(Path.of(args[0]))) {
                String[] words = line.split("\t", -1);
                if (words.length > 1) ASKED.computeIfAbsent(words[0], k -> new ArrayList<>()).add(words);
            }
            switch (one("do")) {
                case "resolve" -> new Maven().resolve(true);
                case "find" -> new Maven().find(one("name"));
                case "bind" -> bind();
                case "build" -> Build.run();
                default -> throw new Problem("nothing to do: " + one("do"));
            }
            PrintStream out = new PrintStream(new FileOutputStream(FileDescriptor.out), false, StandardCharsets.UTF_8);
            out.print(ANSWER);
            out.flush();
        } catch (Problem e) {
            System.err.println(e.getMessage());
            System.exit(1);
        }
    }

    static void bind() throws Exception {
        List<Path> jars = new Maven().resolve(false);
        Path out = Path.of(one("out"));
        Files.createDirectories(out);
        write(out.resolve("classpath"), jars.stream().map(p -> p + "\n").collect(Collectors.joining()));
        new Binder(jars, out).run();
    }

    static void write(Path file, String text) throws IOException {
        if (Files.isRegularFile(file) && Files.readString(file).equals(text)) return;
        Files.createDirectories(file.getParent());
        Files.writeString(file, text);
    }

    static void clear(Path dir) throws IOException {
        if (!Files.exists(dir)) return;
        try (Stream<Path> all = Files.walk(dir)) {
            for (Path p : all.sorted(Comparator.reverseOrder()).toList()) {
                p.toFile().setWritable(true);
                Files.delete(p);
            }
        }
    }

    // ------------------------------------------------------ Maven's packages

    static final class Maven {
        record Dep(String group, String artifact, String version, String classifier, String type, String scope,
                boolean optional, List<String> without) {
            String key() {
                return group + ":" + artifact + (classifier.isEmpty() ? "" : ":" + classifier);
            }
        }

        record Pom(Map<String, String> properties, Map<String, Dep> managed, List<Dep> dependencies, String license) {}

        record Wanted(Dep dep, int depth, List<String> without, String by) {}

        final Path cache = Path.of(one("cache").isEmpty() ? "." : one("cache"));
        final boolean offline = !asked("offline").isEmpty();
        final List<String> repositories = new ArrayList<>();
        final Map<String, Pom> poms = new HashMap<>();
        final Map<String, String[]> locked = new HashMap<>();
        HttpClient http;

        Maven() {
            for (String[] r : asked("repo")) repositories.add(r[1].replaceAll("/+$", ""));
            repositories.add("https://repo1.maven.org/maven2");
            for (String[] l : asked("lock")) locked.put(l[1], l);
        }

        // The jars of `[java-dependencies]` and of what they need: of each
        // artifact the version named nearest the project, as Maven takes it.
        List<Path> resolve(boolean say) throws Exception {
            Map<String, Dep> chosen = new LinkedHashMap<>();
            ArrayDeque<Wanted> queue = new ArrayDeque<>();
            Set<String> direct = new HashSet<>();
            for (String[] d : asked("dep")) {
                String[] parts = d[2].split(":");
                if (parts.length < 3 || parts.length > 4) {
                    throw new Problem("the Java dependency `" + d[1] + "` is \"" + d[2]
                            + "\"; write it as \"group:artifact:version\", such as \"org.apache.pdfbox:pdfbox:3.0.3\"");
                }
                Dep dep = new Dep(parts[0], parts[1], parts[2], parts.length > 3 ? parts[3] : "", "jar", "compile", false, List.of());
                direct.add(dep.key());
                queue.add(new Wanted(dep, 0, List.of(), "dovy.toml"));
            }
            while (!queue.isEmpty()) {
                Wanted w = queue.poll();
                Dep d = w.dep;
                if (chosen.containsKey(d.key())) continue;
                String[] pin = locked.get(d.key());
                String version = d.version;
                if (version.startsWith("[") || version.startsWith("(")) {
                    version = pin != null && within(version, pin[2]) ? pin[2] : newest(d, version);
                }
                d = new Dep(d.group, d.artifact, version, d.classifier, d.type, d.scope, d.optional, d.without);
                chosen.put(d.key(), d);
                Pom pom = pom(d.group, d.artifact, version, w.by);
                for (Dep next : pom.dependencies) {
                    if (next.optional || !(next.scope.equals("compile") || next.scope.equals("runtime"))) continue;
                    if (!Set.of("jar", "bundle", "ejb", "maven-plugin", "eclipse-plugin").contains(next.type)) continue;
                    if (excluded(next, w.without)) continue;
                    if (next.version.isEmpty()) {
                        throw new Problem(d.key() + ":" + version + " needs " + next.key() + " and does not say which version");
                    }
                    List<String> without = new ArrayList<>(w.without);
                    without.addAll(next.without);
                    queue.add(new Wanted(next, w.depth + 1, without, d.key() + ":" + version));
                }
            }
            List<Path> jars = new ArrayList<>();
            for (Dep d : chosen.values()) {
                Pom pom = poms.get(d.group + ":" + d.artifact + ":" + d.version);
                String file = d.artifact + "-" + d.version + (d.classifier.isEmpty() ? "" : "-" + d.classifier) + ".jar";
                Path jar = fetch(d.group.replace('.', '/') + "/" + d.artifact + "/" + d.version + "/" + file, false);
                if (jar == null) {
                    // One that only gathers others has no jar of its own.
                    if (!direct.contains(d.key()) || !pom.dependencies.isEmpty()) continue;
                    throw new Problem("no " + file + " for " + d.key() + ":" + d.version + " in " + String.join(", ", repositories));
                }
                String sum = sha256(jar);
                String[] pin = locked.get(d.key());
                if (pin != null && pin[2].equals(d.version) && !pin[3].isEmpty() && !pin[3].equals(sum)) {
                    throw new Problem(d.key() + ":" + d.version + " has the checksum " + sum + ", but dovy.lock expects " + pin[3]);
                }
                answer("lock", d.key(), d.version, sum, pom.license);
                jars.add(jar);
                if (say && direct.contains(d.key())) {
                    String main = mainPackage(jar);
                    if (!main.isEmpty()) answer("package", d.key(), main);
                }
            }
            for (String[] j : asked("jar")) {
                Path jar = Path.of(j[1]);
                if (!Files.exists(jar)) throw new Problem("the Java dependency " + j[1] + " does not exist");
                jars.add(jar);
                if (say) {
                    String main = mainPackage(jar);
                    if (!main.isEmpty()) answer("package", j[1], main);
                }
            }
            return jars;
        }

        // The newest release of `group:artifact`, for `dovy add --java`.
        void find(String name) throws Exception {
            String[] parts = name.split(":");
            Path file = fetch(parts[0].replace('.', '/') + "/" + parts[1] + "/maven-metadata.xml", true);
            if (file == null) throw new Problem("there is no " + name + " in " + String.join(", ", repositories));
            String best = null;
            Matcher m = Pattern.compile("<version>([^<]+)</version>").matcher(Files.readString(file));
            while (m.find()) {
                String v = m.group(1).trim();
                boolean final_ = Arrays.stream(v.split("[.-]")).allMatch(p -> rank(p) >= 3);
                if (final_ && (best == null || compare(v, best) > 0)) best = v;
            }
            if (best == null) throw new Problem(name + " has no release yet; name a version, " + name + ":VERSION");
            answer("version", best);
        }

        static boolean excluded(Dep d, List<String> without) {
            for (String w : without) {
                String[] p = w.split(":");
                if ((p[0].equals("*") || p[0].equals(d.group)) && (p[1].equals("*") || p[1].equals(d.artifact))) return true;
            }
            return false;
        }

        // The package a program most likely imports: the shortest name that
        // has public classes.
        static String mainPackage(Path jar) throws IOException {
            return Binder.packagesOf(jar).stream()
                    .filter(p -> !p.contains("internal") && !p.contains("shaded"))
                    .min(Comparator.comparingInt((String p) -> p.split("\\.").length).thenComparing(p -> p)).orElse("");
        }

        Pom pom(String group, String artifact, String version, String by) throws Exception {
            String id = group + ":" + artifact + ":" + version;
            Pom known = poms.get(id);
            if (known != null) return known;
            Path file = fetch(group.replace('.', '/') + "/" + artifact + "/" + version + "/" + artifact + "-" + version + ".pom", false);
            if (file == null) {
                throw new Problem("there is no " + id + " in " + String.join(", ", repositories) + " (asked for by " + by + ")");
            }
            var factory = javax.xml.parsers.DocumentBuilderFactory.newInstance();
            factory.setFeature("http://apache.org/xml/features/disallow-doctype-decl", true);
            Element root;
            try {
                root = factory.newDocumentBuilder().parse(file.toFile()).getDocumentElement();
            } catch (org.xml.sax.SAXException e) {
                throw new Problem("cannot read the POM of " + id + ": " + e.getMessage());
            }
            Map<String, String> properties = new HashMap<>();
            Map<String, Dep> managed = new HashMap<>();
            List<Dep> dependencies = new ArrayList<>();
            String license = "";
            String os = System.getProperty("os.name").toLowerCase(Locale.ROOT);
            os = os.contains("mac") ? "osx" : os.contains("win") ? "windows" : "linux";
            String arch = System.getProperty("os.arch").equals("aarch64") ? "aarch_64" : "x86_64";
            properties.put("os.detected.name", os);
            properties.put("os.detected.arch", arch);
            properties.put("os.detected.classifier", os + "-" + arch);
            Element parent = child(root, "parent");
            if (parent != null) {
                Pom up = pom(text(parent, "groupId"), text(parent, "artifactId"), text(parent, "version"), id);
                properties.putAll(up.properties);
                managed.putAll(up.managed);
                dependencies.addAll(up.dependencies);
                license = up.license;
                properties.put("project.parent.version", text(parent, "version"));
                properties.put("project.parent.groupId", text(parent, "groupId"));
            }
            Element own = child(root, "properties");
            if (own != null) for (Element e : children(own)) properties.put(e.getTagName(), e.getTextContent().trim());
            for (String p : List.of("project.", "pom.", "")) {
                properties.put(p + "groupId", group);
                properties.put(p + "artifactId", artifact);
                properties.put(p + "version", version);
            }
            Element licenses = child(root, "licenses");
            if (licenses != null) {
                license = children(licenses).stream().map(l -> text(l, "name")).filter(s -> !s.isEmpty())
                        .map(s -> s.replaceAll("\\s+", " ")).collect(Collectors.joining(", "));
            }
            Element management = child(root, "dependencyManagement");
            if (management != null && child(management, "dependencies") != null) {
                List<Dep> gathered = new ArrayList<>();
                for (Element e : children(child(management, "dependencies"))) {
                    Dep d = dep(e, properties, Map.of());
                    if (d.scope.equals("import")) gathered.add(d);
                    else managed.put(d.key(), d);
                }
                for (Dep d : gathered) pom(d.group, d.artifact, d.version, id).managed.forEach(managed::putIfAbsent);
            }
            Element list = child(root, "dependencies");
            if (list != null) {
                for (Element e : children(list)) {
                    Dep d = dep(e, properties, managed);
                    dependencies.removeIf(o -> o.key().equals(d.key()));
                    dependencies.add(d);
                }
            }
            Pom made = new Pom(properties, managed, dependencies, license);
            poms.put(id, made);
            return made;
        }

        static Dep dep(Element e, Map<String, String> properties, Map<String, Dep> managed) {
            Function<String, String> of = name -> fill(text(e, name), properties);
            List<String> without = new ArrayList<>();
            Element x = child(e, "exclusions");
            if (x != null) for (Element one : children(x)) without.add(fill(text(one, "groupId"), properties) + ":" + fill(text(one, "artifactId"), properties));
            String type = of.apply("type");
            Dep d = new Dep(of.apply("groupId"), of.apply("artifactId"), of.apply("version"), of.apply("classifier"),
                    type.isEmpty() ? "jar" : type, of.apply("scope"), of.apply("optional").equals("true"), without);
            Dep m = managed.get(d.key());
            if (m != null) {
                without.addAll(m.without);
                d = new Dep(d.group, d.artifact, d.version.isEmpty() ? m.version : d.version, d.classifier, d.type,
                        d.scope.isEmpty() ? m.scope : d.scope, d.optional || m.optional, without);
            }
            return d.scope.isEmpty() ? new Dep(d.group, d.artifact, d.version, d.classifier, d.type, "compile", d.optional, d.without) : d;
        }

        static final Pattern PROPERTY = Pattern.compile("\\$\\{([^}]+)}");

        static String fill(String text, Map<String, String> properties) {
            for (int i = 0; i < 10 && text.contains("${"); i++) {
                text = PROPERTY.matcher(text).replaceAll(m -> Matcher.quoteReplacement(properties.getOrDefault(m.group(1), m.group())));
            }
            return text;
        }

        static List<Element> children(Element of) {
            List<Element> out = new ArrayList<>();
            for (Node n = of.getFirstChild(); n != null; n = n.getNextSibling()) if (n instanceof Element e) out.add(e);
            return out;
        }

        static Element child(Element of, String name) {
            for (Element e : children(of)) if (e.getTagName().equals(name)) return e;
            return null;
        }

        static String text(Element of, String name) {
            Element e = child(of, name);
            return e == null ? "" : e.getTextContent().trim();
        }

        // ------------------------------------------ versions within a range

        String newest(Dep d, String range) throws Exception {
            Path file = fetch(d.group.replace('.', '/') + "/" + d.artifact + "/maven-metadata.xml", true);
            String best = null;
            if (file != null) {
                Matcher m = Pattern.compile("<version>([^<]+)</version>").matcher(Files.readString(file));
                while (m.find()) {
                    String v = m.group(1).trim();
                    if (within(range, v) && (best == null || compare(v, best) > 0)) best = v;
                }
            }
            if (best == null) throw new Problem("no version of " + d.key() + " is within " + range);
            return best;
        }

        static boolean within(String ranges, String version) {
            Matcher m = Pattern.compile("([\\[(])([^,\\])]*)(,?)([^\\])]*)([\\])])").matcher(ranges);
            while (m.find()) {
                String low = m.group(2).trim(), high = m.group(4).trim();
                if (m.group(3).isEmpty()) high = low;
                int a = low.isEmpty() ? 1 : compare(version, low), b = high.isEmpty() ? -1 : compare(version, high);
                if ((a > 0 || a == 0 && m.group(1).equals("[")) && (b < 0 || b == 0 && m.group(5).equals("]"))) return true;
            }
            return false;
        }

        static int compare(String a, String b) {
            String[] x = a.toLowerCase(Locale.ROOT).split("[.-]"), y = b.toLowerCase(Locale.ROOT).split("[.-]");
            for (int i = 0; i < Math.max(x.length, y.length); i++) {
                String p = i < x.length ? x[i] : "", q = i < y.length ? y[i] : "";
                int c = Integer.compare(rank(p), rank(q));
                if (c == 0 && rank(p) == 5) c = new java.math.BigInteger(p).compareTo(new java.math.BigInteger(q));
                if (c == 0) c = p.compareTo(q);
                if (c != 0 && !(p.matches("0*") && q.matches("0*"))) return c;
            }
            return 0;
        }

        static int rank(String part) {
            if (part.matches("[0-9]+")) return 5;
            if (part.isEmpty() || part.equals("final") || part.equals("ga") || part.equals("release")) return 3;
            return part.startsWith("a") ? 0 : part.startsWith("b") ? 1 : part.startsWith("snapshot") ? -1
                    : part.startsWith("rc") || part.startsWith("cr") || part.startsWith("m") ? 2 : 4;
        }

        // ------------------------------------------------------ downloading

        // A file of a repository, kept in the cache; null when none has it.
        Path fetch(String path, boolean again) throws Exception {
            Path to = cache.resolve(path);
            if (Files.isRegularFile(to) && (!again || offline)) return to;
            boolean asked = false;
            for (String repo : repositories) {
                String url = repo + "/" + path;
                if (url.startsWith("file:")) {
                    Path from = Path.of(URI.create(url));
                    if (Files.isRegularFile(from)) return from;
                    continue;
                }
                if (offline) {
                    asked = true;
                    continue;
                }
                byte[] body = get(url);
                if (body == null) continue;
                // Maven's repositories keep the checksum of each file.
                byte[] sum = get(url + ".sha1");
                if (sum != null) {
                    String want = new String(sum, StandardCharsets.UTF_8).trim().split("\\s+")[0].toLowerCase(Locale.ROOT);
                    if (want.length() == 40 && !want.equals(hex(MessageDigest.getInstance("SHA-1").digest(body)))) {
                        throw new Problem(url + " does not have the checksum its repository gives");
                    }
                }
                Files.createDirectories(to.getParent());
                Path part = to.resolveSibling(to.getFileName() + ".part" + ProcessHandle.current().pid());
                Files.write(part, body);
                Files.move(part, to, StandardCopyOption.REPLACE_EXISTING, StandardCopyOption.ATOMIC_MOVE);
                return to;
            }
            if (asked) throw new Problem(path.substring(path.lastIndexOf('/') + 1) + " is not in the cache, and --offline keeps the network out");
            return null;
        }

        byte[] get(String url) throws Exception {
            if (http == null) http = client();
            HttpResponse<byte[]> r;
            for (int turn = 0;; turn++) {
                try {
                    var request = HttpRequest.newBuilder(URI.create(url)).timeout(java.time.Duration.ofMinutes(5)).header("User-Agent", "dovy").build();
                    r = http.send(request, HttpResponse.BodyHandlers.ofByteArray());
                    if (r.statusCode() < 500 || turn == 2) break;
                } catch (IOException e) {
                    if (turn == 2) throw new Problem("cannot fetch " + url + ": " + e);
                }
                Thread.sleep(500L << turn);
            }
            if (r.statusCode() == 200) return r.body();
            if (r.statusCode() == 404) return null;
            throw new Problem("cannot fetch " + url + ": status " + r.statusCode());
        }

        // With the proxy and the certificates that the environment names, as
        // the rest of `dovy` uses them.
        static HttpClient client() throws Exception {
            var b = HttpClient.newBuilder().followRedirects(HttpClient.Redirect.NORMAL).connectTimeout(java.time.Duration.ofSeconds(30));
            String proxy = env("HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy");
            if (proxy != null) {
                URI at = URI.create(proxy.contains("://") ? proxy : "http://" + proxy);
                String without = Objects.requireNonNullElse(env("NO_PROXY", "no_proxy"), "");
                var address = new InetSocketAddress(at.getHost(), at.getPort() < 0 ? 80 : at.getPort());
                b.proxy(new ProxySelector() {
                    public List<Proxy> select(URI uri) {
                        for (String n : without.split(",")) {
                            String name = n.trim().replaceFirst("^\\*?\\.", "");
                            if (!name.isEmpty() && (uri.getHost().equals(name) || uri.getHost().endsWith("." + name))) return List.of(Proxy.NO_PROXY);
                        }
                        return List.of(new Proxy(Proxy.Type.HTTP, address));
                    }

                    public void connectFailed(URI uri, SocketAddress sa, IOException e) {}
                });
                String user = at.getUserInfo();
                if (user != null) {
                    System.setProperty("jdk.http.auth.tunneling.disabledSchemes", "");
                    String[] parts = user.split(":", 2);
                    b.authenticator(new Authenticator() {
                        protected PasswordAuthentication getPasswordAuthentication() {
                            return new PasswordAuthentication(parts[0], (parts.length > 1 ? parts[1] : "").toCharArray());
                        }
                    });
                }
            }
            String certificates = env("SSL_CERT_FILE", "CURL_CA_BUNDLE", "REQUESTS_CA_BUNDLE");
            if (certificates != null && Files.isRegularFile(Path.of(certificates))) {
                KeyStore store = KeyStore.getInstance(KeyStore.getDefaultType());
                store.load(null, null);
                int n = 0;
                try (InputStream in = Files.newInputStream(Path.of(certificates))) {
                    for (var c : java.security.cert.CertificateFactory.getInstance("X.509").generateCertificates(in)) store.setCertificateEntry("c" + n++, c);
                }
                var trust = javax.net.ssl.TrustManagerFactory.getInstance(javax.net.ssl.TrustManagerFactory.getDefaultAlgorithm());
                trust.init(store);
                var tls = javax.net.ssl.SSLContext.getInstance("TLS");
                tls.init(null, trust.getTrustManagers(), null);
                b.sslContext(tls);
            }
            return b.build();
        }

        static String env(String... names) {
            for (String n : names) {
                String v = System.getenv(n);
                if (v != null && !v.isEmpty()) return v;
            }
            return null;
        }
    }

    static String hex(byte[] bytes) {
        return HexFormat.of().formatHex(bytes);
    }

    static String sha256(Path file) throws Exception {
        return hex(MessageDigest.getInstance("SHA-256").digest(Files.readAllBytes(file)));
    }

    // ------------------------------------------------- reading the classes

    // Loads the classes without running anything of theirs. One that a
    // library names and does not bring, an optional dependency of its own,
    // is made up, empty: what uses it is left out of the binding.
    static final class Loader extends URLClassLoader {
        final Set<String> invented = new HashSet<>();

        Loader(List<Path> jars) throws MalformedURLException {
            super(urls(jars), ClassLoader.getPlatformClassLoader());
        }

        static URL[] urls(List<Path> jars) throws MalformedURLException {
            URL[] out = new URL[jars.size()];
            for (int i = 0; i < out.length; i++) out[i] = jars.get(i).toUri().toURL();
            return out;
        }

        @Override protected Class<?> findClass(String name) throws ClassNotFoundException {
            try {
                return super.findClass(name);
            } catch (ClassNotFoundException e) {
                invented.add(name);
                byte[] made = java.lang.classfile.ClassFile.of().build(java.lang.constant.ClassDesc.of(name),
                        b -> b.withFlags(java.lang.classfile.ClassFile.ACC_PUBLIC | java.lang.classfile.ClassFile.ACC_INTERFACE | java.lang.classfile.ClassFile.ACC_ABSTRACT));
                return defineClass(name, made, 0, made.length);
            }
        }
    }

    static final Set<String> KEYWORDS = Set.of(("and as assert async await break class const continue else enum extend false for fun if import in inout internal"
            + " is let match mut not null or override protected pub return self Self static super then trait true type unsafe use value var weak where while").split(" "));

    // How a type crosses: `in` is Dovy's type of an argument, `out` of a
    // result; `put` writes the Dovy value `x` to the call `j_`, `take` reads
    // one from it; `read` and `write` are the same in Java.
    record Conv(String in, String out, boolean nullable, UnaryOperator<String> put, String take, String read, UnaryOperator<String> write) {}

    static final class Binder {
        // An imported package, or a class in one.
        record Package(String java, String dovy, int number) {}

        final Loader loader;
        final Path out;
        final boolean trimmed = !asked("uses").isEmpty();
        final Set<String> words = new HashSet<>();
        final Map<String, List<Package>> packages = new LinkedHashMap<>();
        final Map<Class<?>, Integer> numbers = new LinkedHashMap<>();
        final Map<Class<?>, Map<String, String>> named = new HashMap<>();
        final Map<Class<?>, Integer> enums = new LinkedHashMap<>();
        final Map<Integer, StringBuilder> glue = new TreeMap<>();
        final Map<Integer, StringBuilder> cases = new TreeMap<>();
        final Map<Integer, Integer> next = new HashMap<>();

        // Of the package that is written now.
        Package here;
        String prefix = "";
        Set<Package> used = new LinkedHashSet<>();

        Binder(List<Path> jars, Path out) throws Exception {
            loader = new Loader(jars);
            this.out = out;
            Pattern word = Pattern.compile("[A-Za-z_][A-Za-z0-9_]*");
            for (String[] u : asked("uses")) {
                Matcher m = word.matcher(Files.readString(Path.of(u[1])));
                while (m.find()) words.add(m.group());
            }
            for (String[] i : asked("import")) {
                packages.computeIfAbsent(i[1], k -> new ArrayList<>()).add(new Package(i[1], i[2], packages.values().stream().mapToInt(List::size).sum()));
            }
            for (String name : packages.keySet()) {
                List<Class<?>> classes = new ArrayList<>();
                for (String c : classesOf(name, jars)) {
                    try {
                        Class<?> k = Class.forName(c, false, loader);
                        if (visible(k) && !k.isAnnotation() && !k.isAnonymousClass() && !k.isLocalClass() && !k.isSynthetic()) classes.add(k);
                    } catch (LinkageError | ClassNotFoundException e) {
                        // A class of a newer Java, or one that is broken.
                    }
                }
                if (classes.isEmpty()) {
                    List<String> known = new ArrayList<>();
                    for (Path j : jars) known.addAll(packagesOf(j));
                    String near = known.stream().filter(p -> !p.contains("internal")).distinct().sorted().limit(12).collect(Collectors.joining(", "));
                    throw new Problem("no public class is in the Java package `" + name + "`"
                            + (known.isEmpty() ? "; add its library with `dovy add --java group:artifact:version`" : "; the project's libraries have " + near));
                }
                classes.sort(Comparator.comparing(Class::getName));
                for (Class<?> k : classes) {
                    if (converted(k)) continue;
                    numbers.put(k, numbers.size() + 1);
                    if (k.isEnum()) enums.put(k, enums.size());
                }
            }
        }

        static List<String> packagesOf(Path jar) throws IOException {
            TreeSet<String> out = new TreeSet<>();
            for (String c : entries(jar)) if (c.contains(".")) out.add(c.substring(0, c.lastIndexOf('.')));
            return new ArrayList<>(out);
        }

        // The classes of a jar, or of a folder of classes.
        static List<String> entries(Path jar) throws IOException {
            List<String> names = new ArrayList<>();
            if (Files.isDirectory(jar)) {
                try (Stream<Path> all = Files.walk(jar)) {
                    all.filter(Files::isRegularFile).forEach(p -> names.add(jar.relativize(p).toString().replace(File.separatorChar, '/')));
                }
            } else {
                try (JarFile file = new JarFile(jar.toFile())) {
                    file.stream().forEach(e -> names.add(e.getName()));
                }
            }
            return names.stream().filter(n -> n.endsWith(".class") && !n.startsWith("META-INF/") && !n.endsWith("-info.class"))
                    .map(n -> n.substring(0, n.length() - 6).replace('/', '.')).toList();
        }

        static List<String> classesOf(String name, List<Path> jars) throws IOException {
            List<String> out = new ArrayList<>();
            for (Path jar : jars) {
                for (String c : entries(jar)) if (c.startsWith(name + ".") && c.indexOf('.', name.length() + 1) < 0) out.add(c);
            }
            // Java's own library.
            Path modules = FileSystems.getFileSystem(URI.create("jrt:/")).getPath("/packages", name);
            if (Files.isDirectory(modules)) {
                try (Stream<Path> links = Files.list(modules)) {
                    for (Path m : links.toList()) {
                        Path dir = m.toRealPath().resolve(name.replace('.', '/'));
                        if (!Files.isDirectory(dir)) continue;
                        try (Stream<Path> all = Files.list(dir)) {
                            all.map(p -> p.getFileName().toString()).filter(f -> f.endsWith(".class"))
                                    .forEach(f -> out.add(name + "." + f.substring(0, f.length() - 6)));
                        }
                    }
                }
            }
            return out;
        }

        // What a class of Java's own library shows as a preview, which javac
        // refuses: "" for the class itself, and the names and descriptors of
        // its members.
        final Map<Class<?>, Set<String>> previews = new HashMap<>();

        Set<String> previews(Class<?> c) {
            Set<String> known = previews.get(c);
            if (known != null) return known;
            Set<String> out = new HashSet<>();
            previews.put(c, out);
            if (!c.getModule().isNamed()) return out;
            String mark = "jdk/internal/javac/PreviewFeature;";
            try (InputStream in = c.getModule().getResourceAsStream(c.getName().replace('.', '/') + ".class")) {
                byte[] all = in == null ? new byte[0] : in.readAllBytes();
                if (!new String(all, StandardCharsets.ISO_8859_1).contains(mark)) return out;
                var model = java.lang.classfile.ClassFile.of().parse(all);
                if (marked(model, mark)) out.add("");
                for (var m : model.methods()) if (marked(m, mark)) out.add(m.methodName().stringValue() + m.methodType().stringValue());
                for (var f : model.fields()) if (marked(f, mark)) out.add(f.fieldName().stringValue());
            } catch (IOException e) {
                // Then javac says it.
            }
            return out;
        }

        static boolean marked(java.lang.classfile.AttributedElement of, String mark) {
            return of.findAttribute(java.lang.classfile.Attributes.runtimeInvisibleAnnotations()).stream()
                    .flatMap(a -> a.annotations().stream()).anyMatch(a -> a.className().stringValue().endsWith(mark));
        }

        boolean preview(Executable m) {
            Set<String> all = previews(m.getDeclaringClass());
            if (all.isEmpty()) return false;
            var type = java.lang.invoke.MethodType.methodType(m instanceof Method k ? k.getReturnType() : void.class, m.getParameterTypes());
            return all.contains((m instanceof Method ? m.getName() : "<init>") + type.toMethodDescriptorString());
        }

        boolean visible(Class<?> c) {
            if (c.isArray()) return visible(c.getComponentType());
            if (c.isPrimitive()) return true;
            for (Class<?> k = c; k != null; k = k.getDeclaringClass()) if (previews(k).contains("")) return false;
            if (loader.invented.contains(c.getName())) return false;
            for (Class<?> k = c; k != null; k = k.getDeclaringClass()) if (!Modifier.isPublic(k.getModifiers())) return false;
            Module m = c.getModule();
            return !m.isNamed() || m.isExported(c.getPackageName());
        }

        // ------------------------------------------------------- names

        // What becomes a value of Dovy is no class of the binding.
        static boolean converted(Class<?> c) {
            return PLAIN.containsKey(c) || BOXES.containsKey(c) || c == List.class || c == Set.class || c == Map.class || c == Collection.class
                    || c == Iterable.class || c == Optional.class || c == Object.class;
        }

        // Dovy's own names in a binding.
        static final Set<String> TAKEN = Set.of("List", "Map", "Result", "Bool", "Char", "Int", "String", "Bytes", "Unit", "Duration", "Closeable",
                "Held", "ToJava", "JavaObject", "JavaError", "Ok", "Err");

        // `Outer.Inner` is `OuterInner`.
        static String name(Class<?> c) {
            if (TAKEN.contains(c.getSimpleName()) && c.getDeclaringClass() == null) return "Java" + c.getSimpleName();
            return c.getDeclaringClass() == null ? c.getSimpleName() : name(c.getDeclaringClass()) + c.getSimpleName();
        }

        String dovy(Class<?> c, String before) {
            List<Package> all = packages.get(c.getPackageName());
            Package p = all.get(0);
            for (Package o : all) if (scope(o.dovy).equals(scope(here.dovy))) p = o;
            if (p == here) return before + name(c);
            used.add(p);
            return "j" + p.number + "." + before + name(c);
        }

        static String scope(String dovy) {
            int dot = dovy.lastIndexOf('.');
            return dot < 0 ? "" : dovy.substring(0, dot);
        }

        static String clean(String name) {
            String s = name.replace('$', '_');
            return KEYWORDS.contains(s) || s.equals("j_") ? s + "_" : s;
        }

        static String text(String s) {
            StringBuilder b = new StringBuilder("\"");
            for (char c : s.toCharArray()) {
                switch (c) {
                    case '"', '\\', '$' -> b.append('\\').append(c);
                    case '\n' -> b.append("\\n");
                    default -> b.append(c);
                }
            }
            return b.append('"').toString();
        }

        // ------------------------------------------------------- types

        // What the type variables of `of` and of those above it stand for
        // in `of`.
        static Map<TypeVariable<?>, Type> variables(Class<?> of) {
            Map<TypeVariable<?>, Type> map = new HashMap<>();
            gather(of, map, new HashSet<>());
            return map;
        }

        static void gather(Class<?> c, Map<TypeVariable<?>, Type> map, Set<Class<?>> seen) {
            if (c == null || !seen.add(c)) return;
            List<Type> above = new ArrayList<>(List.of(c.getGenericInterfaces()));
            if (c.getGenericSuperclass() != null) above.add(c.getGenericSuperclass());
            for (Type t : above) {
                if (t instanceof ParameterizedType p) {
                    Class<?> raw = (Class<?>) p.getRawType();
                    for (int i = 0; i < raw.getTypeParameters().length; i++) map.putIfAbsent(raw.getTypeParameters()[i], p.getActualTypeArguments()[i]);
                    gather(raw, map, seen);
                } else if (t instanceof Class<?> k) {
                    gather(k, map, seen);
                }
            }
        }

        static Type resolve(Type t, Map<TypeVariable<?>, Type> map) {
            for (int i = 0; i < 20; i++) {
                if (t instanceof TypeVariable<?> v) t = map.containsKey(v) && map.get(v) != v ? map.get(v) : v.getBounds()[0];
                else if (t instanceof WildcardType w) t = w.getLowerBounds().length > 0 ? w.getLowerBounds()[0] : w.getUpperBounds()[0];
                else return t;
            }
            return Object.class;
        }

        static Class<?> erase(Type t, Map<TypeVariable<?>, Type> map) {
            t = resolve(t, map);
            if (t instanceof Class<?> c) return c;
            if (t instanceof ParameterizedType p) return (Class<?>) p.getRawType();
            if (t instanceof GenericArrayType a) return erase(a.getGenericComponentType(), map).arrayType();
            return Object.class;
        }

        static Type argument(Type t, int i, Map<TypeVariable<?>, Type> map) {
            t = resolve(t, map);
            return t instanceof ParameterizedType p && i < p.getActualTypeArguments().length ? resolve(p.getActualTypeArguments()[i], map) : Object.class;
        }

        static final Conv UNIT = new Conv("Unit", "Unit", false, x -> "", "", "", x -> x + ";");

        static Conv number(String dovy, String java) {
            boolean whole = !dovy.startsWith("f"), wide = dovy.equals("Int") || dovy.equals("f64");
            String kind = whole ? "Int" : "Float", big = whole ? "Int" : "f64";
            return new Conv(dovy, dovy, false, x -> "j_." + (whole ? "int(" : "float(") + (wide ? x : big + "(" + x + ")") + ")",
                    wide ? "j_.take" + kind + "()" : dovy + "(j_.take" + kind + "())",
                    whole ? "(" + java + ") in.i()" : "(" + java + ") in.d()", x -> (whole ? "out.i(" : "out.d(") + x + ");");
        }

        static final Map<Class<?>, Conv> PLAIN = new HashMap<>();
        static final Conv ANY = new Conv("any ToJava", "JavaObject", true, x -> x + ".write(j_)", "JavaObject(j_.takeHeld())", "in.any()", x -> "out.o(" + x + ");");

        static {
            PLAIN.put(void.class, UNIT);
            PLAIN.put(long.class, number("Int", "long"));
            PLAIN.put(int.class, number("i32", "int"));
            PLAIN.put(short.class, number("i16", "short"));
            PLAIN.put(byte.class, number("i8", "byte"));
            PLAIN.put(double.class, number("f64", "double"));
            PLAIN.put(float.class, number("f32", "float"));
            PLAIN.put(boolean.class, new Conv("Bool", "Bool", false, x -> "j_.bool(" + x + ")", "j_.takeBool()", "in.i() != 0", x -> "out.i(" + x + " ? 1 : 0);"));
            PLAIN.put(char.class, new Conv("Char", "Char", false, x -> "j_.char(" + x + ")", "j_.takeChar()", "in.c()", x -> "out.i(" + x + ");"));
            Conv text = new Conv("String", "String", true, x -> "j_.text(" + x + ")", "j_.takeText()", "in.s()", x -> "out.s(" + x + ");");
            PLAIN.put(String.class, text);
            PLAIN.put(CharSequence.class, texts(text, "in.s()", x -> x + ".toString()"));
            PLAIN.put(char[].class, texts(text, "in.s().toCharArray()", x -> "new String(" + x + ")"));
            PLAIN.put(File.class, texts(text, "new java.io.File(in.s())", x -> x + ".toString()"));
            PLAIN.put(Path.class, texts(text, "java.nio.file.Path.of(in.s())", x -> x + ".toString()"));
            PLAIN.put(URI.class, texts(text, "java.net.URI.create(in.s())", x -> x + ".toString()"));
            PLAIN.put(URL.class, texts(text, "java.net.URI.create(in.s()).toURL()", x -> x + ".toString()"));
            PLAIN.put(Charset.class, texts(text, "java.nio.charset.Charset.forName(in.s())", x -> x + ".name()"));
            PLAIN.put(java.time.Duration.class, new Conv("Duration", "Duration", true, x -> "j_.duration(" + x + ")", "j_.takeDuration()",
                    "in.duration()", x -> "out.duration(" + x + ");"));
            PLAIN.put(byte[].class, new Conv("Bytes", "Bytes", true, x -> "j_.bytes(" + x + ")", "j_.takeBytes()", "in.b()", x -> "out.b(" + x + ");"));
        }

        // `read` for a value that is not null.
        static Conv texts(Conv text, String read, UnaryOperator<String> show) {
            return new Conv(text.in, text.out, true, text.put, text.take, read, x -> "out.s(" + show.apply(x) + ");");
        }

        static final Map<Class<?>, Class<?>> BOXES = Map.of(Long.class, long.class, Integer.class, int.class, Short.class, short.class, Byte.class, byte.class,
                Double.class, double.class, Float.class, float.class, Boolean.class, boolean.class, Character.class, char.class);

        // An imported class or interface as a type of Dovy, or null.
        boolean bound(Class<?> c) {
            return numbers.containsKey(c);
        }

        Conv conv(Type type, Map<TypeVariable<?>, Type> map) {
            type = resolve(type, map);
            Class<?> c = erase(type, map);
            if (bound(c)) {
                String at = c.getCanonicalName(), plain = dovy(c, "");
                if (c.isEnum()) {
                    return new Conv(plain, plain, true, x -> "j_.int(" + x + ".index())", plain + ".at(j_.takeInt())",
                            at + ".values()[(int) in.i()]", x -> "out.i(" + x + ".ordinal());");
                }
                return new Conv(c.isInterface() ? "any " + dovy(c, "Is") : plain, plain, true, x -> x + ".write(j_)", plain + "(j_.takeHeld())",
                        "(" + at + ") in.any()", x -> "out.o(" + x + ");");
            }
            Conv p = PLAIN.get(c);
            if (p != null) return p;
            if (BOXES.containsKey(c)) {
                Conv b = PLAIN.get(BOXES.get(c));
                String one = c.getSimpleName();
                return new Conv(b.in, b.out, true, x -> "j_.some()\n" + b.put.apply(x), "j_.boxed { " + b.take + " }", "(" + one + ") in.box(() -> (" + one + ") (" + b.read + "))",
                        x -> "{ out.i(1); " + b.write.apply(x) + " }");
            }
            if (c.isArray()) {
                Class<?> of = c.getComponentType();
                Conv e = conv(type instanceof GenericArrayType g ? g.getGenericComponentType() : of, map);
                if (of.isPrimitive()) {
                    return list(e, "in." + of.getName() + "s()", x -> "out.i(" + x + ".length); for (var i_ : " + x + ") " + e.write.apply("i_"));
                }
                String raw = erase(of, map).getCanonicalName();
                return list(e, "in.array(new " + raw(raw) + ", " + reader(e) + ")", x -> "out.list(java.util.Arrays.asList(" + x + "), " + writer(e, raw) + ");");
            }
            if (c == List.class || c == Collection.class || c == Set.class || c == Iterable.class) {
                Type item = argument(type, 0, map);
                Conv e = conv(item, map);
                String raw = erase(item, map).getCanonicalName();
                return list(e, (c == Set.class ? "in.set(" : "in.list(") + reader(e) + ")", x -> "out.list((java.lang.Iterable<?>) " + x + ", " + writer(e, raw) + ");");
            }
            if (c == Map.class) {
                Type key = argument(type, 0, map), item = argument(type, 1, map);
                Conv k = conv(key, map), v = conv(item, map);
                if (KEYS.contains(k.out) && v.in != null) {
                    return new Conv("Map<" + k.in + ", " + v.in + ">", "Map<" + k.out + ", " + v.out + ">", true,
                            x -> "j_.map(" + x + ") { k_, v_ -> " + inline(k.put.apply("k_"), v.put.apply("v_")) + " }",
                            "j_.takeMap({ " + k.take + " }, { " + v.take + " })", "in.map(" + reader(k) + ", " + reader(v) + ")",
                            x -> "out.map((java.util.Map<?, ?>) " + x + ", " + writer(k, erase(key, map).getCanonicalName()) + ", " + writer(v, erase(item, map).getCanonicalName()) + ");");
                }
            }
            if (c == Optional.class) {
                Type item = argument(type, 0, map);
                Conv e = conv(item, map);
                String raw = erase(item, map).getCanonicalName();
                // It holds no null, so what is not there is Dovy's null.
                return new Conv(null, e.out + "?", false, null, "j_.orNull { " + e.take + " }", null,
                        x -> "out.opt(" + x + ", " + writer(e, raw) + ");");
            }
            if (c == InputStream.class) {
                return new Conv("Bytes", "JavaObject", true, x -> "j_.bytes(" + x + ")", ANY.take, "new java.io.ByteArrayInputStream(in.b())", ANY.write);
            }
            if (c == Object.class) return ANY;
            String at = c.getCanonicalName();
            return new Conv(ANY.in, ANY.out, true, ANY.put, ANY.take, "(" + at + ") in.any()", ANY.write);
        }

        // `Foo[0]`, or `Foo[0][]` for an array of arrays.
        static String raw(String element) {
            int at = element.indexOf('[');
            return at < 0 ? element + "[0]" : element.substring(0, at) + "[0]" + element.substring(at);
        }

        static final Set<String> KEYS = Set.of("String", "Int", "i32", "i16", "i8", "Bool", "Char");

        static int counted;

        // A name for a parameter inside another function's.
        static String fresh(String of) {
            return of + counted++;
        }

        static Conv list(Conv e, String read, UnaryOperator<String> write) {
            String v = fresh("e");
            return new Conv(e.in == null ? null : "List<" + e.in + ">", "List<" + e.out + ">", true, x -> "j_.list(" + x + ") { " + v + " -> " + inline(e.put.apply(v)) + " }",
                    "j_.takeList { " + e.take + " }", read, write);
        }

        static String inline(String... parts) {
            String all = String.join("\n", parts);
            return all.contains("\n") ? "\n" + all + "\n" : all;
        }

        static String reader(Conv e) {
            return "() -> " + (e.nullable ? "in.nil() ? null : " : "") + e.read;
        }

        static String writer(Conv e, String raw) {
            String o = fresh("o"), x = fresh("x");
            return o + " -> { var " + x + " = (" + raw + ") " + o + "; " + (e.nullable ? "if (" + x + " == null) out.nil(); else " : "") + e.write.apply(x) + " }";
        }

        // ------------------------------------------------------ functions

        // The methods that an object of the interface must have, without
        // those every object has.
        static List<Method> wanted(Class<?> c) {
            Map<String, Method> out = new TreeMap<>();
            for (Method m : methods(c)) {
                if (!Modifier.isAbstract(m.getModifiers()) || everyone(m)) continue;
                String key = m.getName() + Arrays.toString(erased(m, variables(c)));
                Method old = out.get(key);
                if (old == null || old.getReturnType().isAssignableFrom(m.getReturnType())) out.put(key, m);
            }
            return new ArrayList<>(out.values());
        }

        static Class<?>[] erased(Executable m, Map<TypeVariable<?>, Type> map) {
            Type[] all = generic(m);
            Class<?>[] out = new Class<?>[all.length];
            for (int i = 0; i < out.length; i++) out[i] = erase(all[i], map);
            return out;
        }

        // The parameters; those of a constructor that Java adds are not in
        // the generic ones.
        static Type[] generic(Executable m) {
            Type[] g = m.getGenericParameterTypes();
            return g.length == m.getParameterCount() ? g : m.getParameterTypes();
        }

        static boolean everyone(Method m) {
            if (m.getDeclaringClass() == Object.class) return true;
            return switch (m.getName()) {
                case "equals" -> m.getParameterCount() == 1 && m.getParameterTypes()[0] == Object.class;
                case "hashCode", "toString", "getClass", "notify", "notifyAll" -> m.getParameterCount() == 0;
                default -> false;
            };
        }

        // The compiler gives a public class a method for each that it has from
        // a class that is not public: the one that is meant, or null for one
        // that only stands for a method with nearer types.
        static Method bridged(Method m) {
            for (Class<?> k = m.getDeclaringClass().getSuperclass(); k != null; k = k.getSuperclass()) {
                for (Method o : k.getDeclaredMethods()) {
                    if (!o.isBridge() && !o.isSynthetic() && o.getName().equals(m.getName()) && o.getReturnType() == m.getReturnType() && Arrays.equals(o.getParameterTypes(), m.getParameterTypes())) {
                        return Modifier.isPublic(k.getModifiers()) ? null : o;
                    }
                }
            }
            return null;
        }

        static Method[] methods(Class<?> c) {
            Method[] all = Arrays.stream(c.getMethods()).map(m -> m.isBridge() ? bridged(m) : m).filter(m -> m != null && !m.isSynthetic()).toArray(Method[]::new);
            Arrays.sort(all, Comparator.comparing(Method::getName).thenComparing(m -> Arrays.toString(m.getParameterTypes())).thenComparing(m -> m.getReturnType().getName()));
            return all;
        }

        // A type of Dovy's functions for a method of an interface, and what
        // Java runs to call one.
        record Function(String type, String wrap, String body) {}

        // `x` is the Dovy function, `fn` its field in Java.
        Function function(Method m, Map<TypeVariable<?>, Type> map, String x, String fn) {
            Type[] params = generic(m);
            Conv r = conv(m.getGenericReturnType(), map);
            Class<?> back = erase(m.getGenericReturnType(), map);
            if (r.in == null || !visible(back)) return null;
            StringBuilder types = new StringBuilder(), wrap = new StringBuilder(), args = new StringBuilder(), body = new StringBuilder();
            body.append("public ").append(back.getCanonicalName()).append(' ').append(m.getName()).append('(');
            StringBuilder puts = new StringBuilder();
            for (int i = 0; i < params.length; i++) {
                Conv p = conv(params[i], map);
                Class<?> e = erase(params[i], map);
                if (!visible(e)) return null;
                String sep = i > 0 ? ", " : "";
                types.append(sep).append(p.out);
                wrap.append("let v").append(i).append(" = ").append(p.take).append('\n');
                args.append(sep).append('v').append(i);
                body.append(sep).append(e.getCanonicalName()).append(" a").append(i);
                puts.append(p.nullable ? "if (a" + i + " == null) out.nil(); else " : "").append(p.write.apply("a" + i)).append(' ');
            }
            body.append(") { try (Bridge.Back k_ = ").append(fn).append(".begin()) { Bridge.Out out = k_.out; ").append(puts).append("Bridge.In in = k_.go(); ");
            if (back != void.class) body.append("return ").append(r.nullable ? "in.nil() ? null : " : "").append(cast(back)).append('(').append(r.read).append("); ");
            body.append("} catch (Throwable e_) { throw Bridge.sneak(e_); } }");
            if (back == void.class) wrap.append(x).append('(').append(args).append(")\nj_.reply()");
            else wrap.append("let r_ = ").append(x).append('(').append(args).append(")\nj_.reply()\n").append(r.put.apply("r_"));
            return new Function("shared (" + types + ") -> " + (r == UNIT ? "Unit" : r.in), wrap.toString(), body.toString());
        }

        static String cast(Class<?> c) {
            return "(" + c.getCanonicalName() + ") ";
        }

        // -------------------------------------------------------- writing

        final StringBuilder text = new StringBuilder();

        void run() throws Exception {
            for (List<Package> all : packages.values()) for (Package p : all) write(p);
            Path src = out.resolve("bridge");
            clear(src.resolve("dovy"));
            StringBuilder members = new StringBuilder("package dovy;\n\n@SuppressWarnings({\"rawtypes\", \"unchecked\", \"deprecation\", \"removal\"})\nfinal class Members {\n");
            members.append("    static void call(int m, Bridge.In in, Bridge.Out out) throws Throwable {\n        switch (m >> 12) {\n");
            for (int c : cases.keySet()) {
                members.append("            case ").append(c).append(" -> C").append(c).append(".call(m & 4095, in, out);\n");
                JavaBind.write(src.resolve("dovy/C" + c + ".java"),
                        "package dovy;\n\n@SuppressWarnings({\"rawtypes\", \"unchecked\", \"deprecation\", \"removal\"})\nfinal class C" + c
                                + " {\n    static void call(int m, Bridge.In in, Bridge.Out out) throws Throwable {\n        switch (m) {\n" + cases.get(c)
                                + "            default -> throw new IllegalStateException(\"this program does not hold the member \" + m);\n        }\n    }\n" + glue.get(c) + "}\n");
            }
            members.append("            default -> throw new IllegalStateException(\"this program does not hold the class \" + (m >> 12));\n        }\n    }\n\n");
            members.append("    static Object constant(int type, int at) {\n        return switch (type) {\n");
            for (var e : enums.entrySet()) {
                members.append("            case ").append(e.getValue()).append(" -> ").append(e.getKey().getCanonicalName()).append(".values()[at];\n");
            }
            members.append("            default -> null;\n        };\n    }\n}\n");
            JavaBind.write(src.resolve("dovy/Members.java"), members.toString());
            JavaBind.write(src.resolve("dovy/Bridge.java"), BRIDGE);
        }

        // Whether the program may use what is called so. A release binds
        // nothing else, so that no one compiles what is never called.
        boolean reached(String name) {
            return !trimmed || words.contains(name) || words.contains(name + "OrNull");
        }

        void write(Package p) throws Exception {
            here = p;
            used = new LinkedHashSet<>();
            text.setLength(0);
            int first = next.size();
            for (Class<?> c : numbers.keySet()) if (c.getPackageName().equals(p.java)) type(c);
            StringBuilder head = new StringBuilder("// The Java package `" + p.java + "`, written by `import java`.\n\nimport javabridge\nimport javabridge.{Held, JavaError, JavaObject, ToJava}\n");
            for (Package o : used) head.append("import ").append(o.dovy).append(" as j").append(o.number).append('\n');
            Path file = out.resolve(p.dovy + ".dovy");
            JavaBind.write(file, head + text.toString());
            answer("binding", file.toString(), p.dovy, p.java);
        }

        // Puts `lines` at `depth`, indented by their braces.
        void put(int depth, String lines) {
            for (String l : lines.split("\n")) {
                String line = l.strip();
                if (line.isEmpty()) {
                    text.append('\n');
                    continue;
                }
                int ends = 0;
                while (ends < line.length() && line.charAt(ends) == '}') ends++;
                int opens = 0, closes = 0;
                boolean quoted = false;
                for (int i = 0; i < line.length(); i++) {
                    char ch = line.charAt(i);
                    if (ch == '\\') i++;
                    else if (ch == '"') quoted = !quoted;
                    else if (!quoted && ch == '{') opens++;
                    else if (!quoted && ch == '}') closes++;
                }
                text.append("    ".repeat(Math.max(0, depth - (line.startsWith("}") ? 1 : 0)))).append(line).append('\n');
                depth += opens - closes;
            }
        }

        // The nearest class above `c` that is imported.
        Class<?> above(Class<?> c) {
            for (Class<?> k = c.getSuperclass(); k != null; k = k.getSuperclass()) if (bound(k)) return k;
            return null;
        }

        static Set<Class<?>> interfaces(Class<?> c) {
            Set<Class<?>> out = new LinkedHashSet<>();
            for (Class<?> k = c; k != null; k = k.getSuperclass()) {
                for (Class<?> i : k.getInterfaces()) {
                    out.add(i);
                    out.addAll(interfaces(i));
                }
            }
            return out;
        }

        // The traits of the imported interfaces of `c` that it does not
        // have through another.
        List<String> traits(Class<?> c, Class<?> up) {
            Set<Class<?>> all = interfaces(c);
            if (up != null) all.removeAll(interfaces(up));
            Set<Class<?>> through = new HashSet<>();
            all.removeIf(i -> !bound(i));
            for (Class<?> i : all) through.addAll(interfaces(i));
            all.removeAll(through);
            return all.stream().map(i -> dovy(i, "Is")).toList();
        }

        void type(Class<?> c) {
            String name = name(c);
            Map<TypeVariable<?>, Type> map = variables(c);
            for (TypeVariable<?> v : c.getTypeParameters()) map.remove(v);
            Class<?> up = c.isEnum() || c.isInterface() ? null : above(c);
            List<String> traits = c.isInterface() ? List.of() : traits(c, up);
            text.append('\n');
            if (c.isInterface()) {
                List<String> over = traits(c, null);
                put(0, "/// What is a `" + c.getCanonicalName() + "`.\npub trait Is" + name + " : " + (over.isEmpty() ? "ToJava" : String.join(", ", over)) + " {}\n");
                text.append('\n');
            }
            Set<String> taken = new HashSet<>(Set.of("held", "show", "write", "isA", "same", "equals", "hashCode", "javaClass", "asText", "asInt", "asFloat", "asBool", "asBytes", "asList", "asMap", "cast", "toString"));
            Map<String, String> names = new HashMap<>();
            if (up != null) names.putAll(named(up));
            put(0, "/// Java's `" + c.getCanonicalName() + "`.");
            if (c.isEnum()) {
                enumeration(c, name, traits);
                taken.addAll(Set.of("index", "at"));
            } else {
                List<String> bases = new ArrayList<>();
                bases.add(up == null ? "JavaObject(held)" : dovy(up, "") + "(held)");
                if (c.isInterface()) bases.add("Is" + name);
                bases.addAll(traits);
                boolean closes = AutoCloseable.class.isAssignableFrom(c);
                if (closes && (up == null || !AutoCloseable.class.isAssignableFrom(up))) bases.add("Closeable");
                put(0, "pub open shared class " + name + "(held: Held) : " + String.join(", ", bases) + " {");
                int is = member(c, "cast", "out.i(in.any() instanceof " + c.getCanonicalName() + " ? 1 : 0);");
                if (kept) put(1, "/// `value` as one of these; null when it isn't one.\npub static fun cast(value: JavaObject): " + name + "? = if javabridge.isOne(" + is + ", value) then " + name + "(value.held) else null");
            }
            // Its constructors, methods and fields, each with a name.
            record Named(String name, Executable what) {}
            List<Named> found = new ArrayList<>();
            if (!Modifier.isAbstract(c.getModifiers()) && !c.isEnum()) {
                List<Constructor<?>> all = new ArrayList<>(List.of(c.getConstructors()));
                Map<String, String> own = new HashMap<>();
                for (Constructor<?> k : order(all, map)) found.add(new Named(choose("new", k, map, taken, own), k));
            }
            Map<String, Class<?>> inherited = new HashMap<>();
            if (up != null) for (Method m : methods(up)) if (!Modifier.isStatic(m.getModifiers())) inherited.put(key(m), erase(m.getGenericReturnType(), variables(up)));
            taken.addAll(names.values());
            Map<String, List<Method>> groups = new TreeMap<>();
            for (Method m : methods(c)) {
                if (everyone(m)) continue;
                if (Modifier.isStatic(m.getModifiers()) && m.getDeclaringClass() != c && bound(m.getDeclaringClass())) continue;
                if (c.isEnum() && (m.getDeclaringClass() == Enum.class || Modifier.isStatic(m.getModifiers()) && (m.getName().equals("values") || m.getName().equals("valueOf")))) continue;
                if (AutoCloseable.class.isAssignableFrom(c) && m.getName().equals("close") && m.getParameterCount() == 0) {
                    if (!inherited.containsKey(key(m)) || m.getDeclaringClass() == c) closing(c, m, map, up != null && AutoCloseable.class.isAssignableFrom(up));
                    names.put(key(m), "close");
                    continue;
                }
                if (inherited.get(key(m)) == erase(m.getGenericReturnType(), map) && !Modifier.isStatic(m.getModifiers())) continue;
                groups.computeIfAbsent(m.getName(), k -> new ArrayList<>()).add(m);
            }
            for (var g : groups.entrySet()) {
                Set<String> seen = new HashSet<>();
                for (Method m : order(g.getValue(), map)) {
                    if (!seen.add(key(m))) continue;
                    if (inherited.containsKey(key(m)) && !Modifier.isStatic(m.getModifiers())) {
                        // One that gives a nearer type than the one above.
                        String as = clean(m.getName()) + "As" + m.getReturnType().getSimpleName().replace("[]", "Array");
                        if (taken.add(as)) found.add(new Named(as, m));
                        continue;
                    }
                    found.add(new Named(choose(clean(m.getName()), m, map, taken, names), m));
                }
            }
            for (Named n : found) executable(c, n.name, n.what, map, taken);
            fields(c, map, taken, up);
            if (c.isInterface()) implementation(c, name, map, taken);
            named.put(c, names);
            text.append("}\n");
        }

        // What each method of an imported class is called, those above it
        // included.
        Map<String, String> named(Class<?> c) {
            Map<String, String> known = named.get(c);
            if (known != null) return known;
            // Its own package may be written later: its names are the same.
            StringBuilder kept = new StringBuilder(text);
            Package at = here;
            Set<Package> uses = used;
            Map<Integer, Integer> counted = new HashMap<>(next);
            Map<Integer, StringBuilder> g = copy(glue), k = copy(cases);
            here = packages.get(c.getPackageName()).get(0);
            used = new LinkedHashSet<>();
            type(c);
            here = at;
            used = uses;
            text.setLength(0);
            text.append(kept);
            next.clear();
            next.putAll(counted);
            glue.clear();
            glue.putAll(g);
            cases.clear();
            cases.putAll(k);
            return named.get(c);
        }

        static Map<Integer, StringBuilder> copy(Map<Integer, StringBuilder> of) {
            Map<Integer, StringBuilder> out = new HashMap<>();
            of.forEach((k, v) -> out.put(k, new StringBuilder(v)));
            return out;
        }

        static String key(Method m) {
            return m.getName() + Arrays.toString(m.getParameterTypes());
        }

        // Overloads in the order they get their names: the plain one goes to
        // that with the fewest parameters, then to text, numbers,
        // constants, objects.
        static <T extends Executable> List<T> order(List<T> all, Map<TypeVariable<?>, Type> map) {
            all.sort(Comparator.comparingInt((T m) -> m.getParameterCount()).thenComparingInt(m -> {
                int sum = 0;
                for (Class<?> p : m.getParameterTypes()) {
                    sum = sum * 7 + (p == String.class ? 0 : p == int.class || p == long.class ? 1 : p.isPrimitive() ? 2 : p.isEnum() ? 3 : p.isArray() ? 5 : p == Object.class ? 6 : 4);
                }
                return sum;
            }).thenComparing(m -> Arrays.toString(m.getParameterTypes())));
            return all;
        }

        // `append(int)` beside `append(String)` is `appendInt`, and
        // `append(int, int)` is `appendInt2`.
        static String choose(String plain, Executable m, Map<TypeVariable<?>, Type> map, Set<String> taken, Map<String, String> names) {
            String name = plain;
            if (taken.contains(name)) {
                StringBuilder b = new StringBuilder(plain);
                Class<?>[] all = m.getParameterTypes();
                for (int i = 0, same = 1; i < all.length; i++, same++) {
                    if (i + 1 < all.length && all[i + 1] == all[i]) continue;
                    String s = all[i].getSimpleName().replace("[]", "Array");
                    b.append(Character.toUpperCase(s.charAt(0))).append(s.substring(1));
                    if (same > 1) b.append(same);
                    same = 0;
                }
                name = b.toString();
                if (m.getParameterCount() == 0) name = plain + "_";
                for (int i = 2; taken.contains(name); i++) name = b.toString() + i;
            }
            taken.add(name);
            if (m instanceof Method k) names.put(key(k), name);
            return name;
        }

        void enumeration(Class<?> c, String name, List<String> traits) {
            Object[] all;
            List<String> constants = new ArrayList<>();
            for (Field f : c.getDeclaredFields()) if (f.isEnumConstant()) constants.add(clean(f.getName()));
            put(0, "pub enum " + name + " : " + (traits.isEmpty() ? "ToJava" : String.join(", ", traits)) + " {");
            for (String k : constants) put(1, k);
            StringBuilder index = new StringBuilder("\n/// Its place, Java's `ordinal()`.\npub fun index(): Int = match self {\n"), at = new StringBuilder("\npub static fun at(place: Int): " + name + " = match place {\n");
            for (int i = 0; i < constants.size(); i++) {
                index.append(name).append('.').append(constants.get(i)).append(" -> ").append(i).append('\n');
                at.append(i).append(" -> ").append(name).append('.').append(constants.get(i)).append('\n');
            }
            put(1, index + "}\n" + at + "else -> fail(\"Java gave a `" + name + "` that its library did not have when this was built\")\n}\n\npub fun write(j_: javabridge.Call) {\nj_.constant(" + enums.get(c) + ", index())\n}");
        }

        // ------------------------------------------------------- members

        // Whether the last member is one that the program may use.
        boolean kept;

        // A member of `c` that runs `body`, and its number.
        int member(Class<?> c, String name, String body) {
            int k = numbers.get(c), n = next.merge(k, 1, Integer::sum);
            if (n > 4095) throw new Problem("`" + c.getName() + "` has too many members");
            kept = reached(name.equals("cast") || name.startsWith("new") ? name(c) : name.endsWith("OrNull") ? name.substring(0, name.length() - 6) : name);
            if (kept) {
                cases.computeIfAbsent(k, x -> new StringBuilder()).append("            case ").append(n).append(" -> m").append(n).append("(in, out);\n");
                glue.computeIfAbsent(k, x -> new StringBuilder()).append("\n    static void m").append(n).append("(Bridge.In in, Bridge.Out out) throws Throwable {\n        ")
                        .append(body).append("\n    }\n");
            }
            return k << 12 | n;
        }

        // Whether the annotation says that a value may be, or is not, null.
        static Boolean nullness(java.lang.annotation.Annotation[]... all) {
            for (var some : all) {
                for (var a : some) {
                    String n = a.annotationType().getSimpleName();
                    if (n.equals("Nullable") || n.equals("CheckForNull")) return true;
                    if (n.equals("NonNull") || n.equals("NotNull") || n.equals("Nonnull")) return false;
                }
            }
            return null;
        }

        // The Dovy parameters of a call: their list, and what writes them;
        // what Java reads them with is added to `reads`. Null when one has a
        // type that a program cannot name.
        String[] parameters(Executable m, Map<TypeVariable<?>, Type> map, List<String> reads) {
            StringBuilder params = new StringBuilder(), puts = new StringBuilder();
            Type[] types = generic(m);
            Parameter[] own = m.getParameters();
            var notes = m.getAnnotatedParameterTypes();
            for (int i = 0; i < types.length; i++) {
                Class<?> e = erase(types[i], map);
                if (!visible(e)) return null;
                String x = own[i].isNamePresent() ? clean(own[i].getName()) : "a" + i;
                if (i > 0) params.append(", ");
                if (e.isInterface() && e.isAnnotationPresent(FunctionalInterface.class) && wanted(e).size() == 1 && types.length > 0) {
                    Map<TypeVariable<?>, Type> inner = variables(e);
                    inner.putAll(map);
                    Type t = resolve(types[i], map);
                    if (t instanceof ParameterizedType p) {
                        for (int k = 0; k < e.getTypeParameters().length; k++) inner.put(e.getTypeParameters()[k], resolve(p.getActualTypeArguments()[k], map));
                    }
                    Function f = function(wanted(e).get(0), inner, x, "f" + i + "_");
                    if (f != null) {
                        params.append(x).append(": ").append(f.type);
                        puts.append("j_.function { j_ ->\n").append(f.wrap).append("\n}\n");
                        // The interface as written in Java, with no types.
                        Map<TypeVariable<?>, Type> plain = variables(e);
                        for (TypeVariable<?> v : e.getTypeParameters()) plain.remove(v);
                        String body = function(wanted(e).get(0), plain, x, "f" + i + "_").body;
                        String made = "new " + e.getCanonicalName() + "() { final Bridge.Fn f" + i + "_ = in.fn(); " + (sameShape(wanted(e).get(0), plain, inner) ? body : typed(wanted(e).get(0), plain, inner, "f" + i + "_")) + " }";
                        reads.add("(" + e.getCanonicalName() + ") " + made);
                        continue;
                    }
                }
                boolean last = m.isVarArgs() && i == types.length - 1 && e.isArray() && !e.getComponentType().isPrimitive();
                Conv k = conv(types[i], map);
                if (k.in == null) return null;
                if (last) {
                    Conv one = conv(resolve(types[i], map) instanceof GenericArrayType g ? g.getGenericComponentType() : e.getComponentType(), map);
                    if (one.in == null) return null;
                    params.append(x).append(": ").append(one.in.startsWith("any ") ? "(" + one.in + ")" : one.in).append("...");
                    puts.append(k.put.apply(x)).append('\n');
                    reads.add(cast(e) + "(" + k.read + ")");
                    continue;
                }
                boolean may = k.nullable && !Boolean.FALSE.equals(nullness(own[i].getAnnotations(), notes[i].getAnnotations()));
                params.append(x).append(": ").append(!may ? k.in : k.in.startsWith("any ") ? "(" + k.in + ")?" : k.in + "?");
                puts.append(may ? "if " + x + " != null {\n" + k.put.apply(x) + "\n} else {\nj_.none()\n}\n" : k.put.apply(x) + "\n");
                reads.add(cast(e) + "(" + (k.nullable ? "in.nil() ? null : " : "") + k.read + ")");
            }
            return new String[] {params.toString(), puts.toString()};
        }

        boolean sameShape(Method m, Map<TypeVariable<?>, Type> a, Map<TypeVariable<?>, Type> b) {
            return Arrays.equals(erased(m, a), erased(m, b)) && erase(m.getGenericReturnType(), a) == erase(m.getGenericReturnType(), b);
        }

        // The method with the types Java erased, over values of the types
        // that the call names.
        String typed(Method m, Map<TypeVariable<?>, Type> plain, Map<TypeVariable<?>, Type> inner, String fn) {
            StringBuilder b = new StringBuilder();
            Class<?>[] outer = erased(m, plain), exact = erased(m, inner);
            Class<?> back = erase(m.getGenericReturnType(), plain);
            b.append("public ").append(back.getCanonicalName()).append(' ').append(m.getName()).append('(');
            StringBuilder puts = new StringBuilder();
            Type[] params = generic(m);
            for (int i = 0; i < outer.length; i++) {
                Conv p = conv(params[i], inner);
                b.append(i > 0 ? ", " : "").append(outer[i].getCanonicalName()).append(" b").append(i);
                puts.append("var a").append(i).append(" = ").append(cast(exact[i])).append('b').append(i).append("; ")
                        .append(p.nullable ? "if (a" + i + " == null) out.nil(); else " : "").append(p.write.apply("a" + i)).append(' ');
            }
            Conv r = conv(m.getGenericReturnType(), inner);
            b.append(") { try (Bridge.Back k_ = ").append(fn).append(".begin()) { Bridge.Out out = k_.out; ").append(puts).append("Bridge.In in = k_.go(); ");
            if (back != void.class) b.append("return ").append(r.nullable ? "in.nil() ? null : " : "").append(cast(erase(m.getGenericReturnType(), inner))).append('(').append(r.read).append("); ");
            return b.append("} catch (Throwable e_) { throw Bridge.sneak(e_); } }").toString();
        }

        static boolean checked(Executable m, Map<TypeVariable<?>, Type> map) {
            for (Type t : m.getGenericExceptionTypes()) {
                Class<?> e = erase(t, map);
                if (!RuntimeException.class.isAssignableFrom(e) && !Error.class.isAssignableFrom(e)) return true;
            }
            return false;
        }

        static String signature(Executable m) {
            String of = m instanceof Constructor<?> ? "new " + m.getDeclaringClass().getSimpleName() : m.getName();
            String thrown = Arrays.stream(m.getExceptionTypes()).map(Class::getSimpleName).collect(Collectors.joining(", "));
            return of + Arrays.stream(m.getGenericParameterTypes()).map(t -> t.getTypeName().replaceAll("([a-z_][A-Za-z0-9_]*\\.)+", "")).collect(Collectors.joining(", ", "(", ")"))
                    + (m instanceof Method k && k.getReturnType() != void.class ? ": " + k.getGenericReturnType().getTypeName().replaceAll("([a-z_][A-Za-z0-9_]*\\.)+", "") : "")
                    + (thrown.isEmpty() ? "" : " throws " + thrown);
        }

        void executable(Class<?> c, String name, Executable m, Map<TypeVariable<?>, Type> map, Set<String> taken) {
            List<String> reads = new ArrayList<>();
            String[] p = preview(m) ? null : parameters(m, map, reads);
            boolean makes = m instanceof Constructor<?>, fixed = makes || Modifier.isStatic(m.getModifiers());
            if (p == null) return;
            Class<?> back = makes ? c : erase(((Method) m).getGenericReturnType(), map);
            if (!visible(back)) return;
            Conv r = conv(makes ? c : ((Method) m).getGenericReturnType(), map);
            boolean throwing = checked(m, map);
            String at = c.getCanonicalName();
            // The values are read in the order in which they were written.
            StringBuilder body = new StringBuilder();
            if (!fixed) body.append("var o_ = (").append(at).append(") in.any(); ");
            for (int i = 0; i < reads.size(); i++) body.append("var p").append(i).append(" = ").append(reads.get(i)).append("; ");
            String args = IntStream.range(0, reads.size()).mapToObj(i -> "p" + i).collect(Collectors.joining(", "));
            String call = makes ? "new " + at + "(" + args + ")" : (fixed ? at : "o_") + "." + m.getName() + "(" + args + ")";
            if (back == void.class) body.append(call).append(";");
            else body.append("var r_ = ").append(cast(back)).append(call).append("; ").append(r.nullable ? "if (r_ == null) out.nil(); else " : "").append(r.write.apply("r_"));
            int id = member(c, name, body.toString());
            if (!kept) return;
            String what = text((makes ? "new " : "") + c.getSimpleName() + (makes ? "" : "." + m.getName()));
            Boolean nulls = makes ? null : nullness(m.getAnnotations(), ((Method) m).getAnnotatedReturnType().getAnnotations());
            boolean may = r.nullable && Boolean.TRUE.equals(nulls);
            method(name, m, fixed, p, r, may, throwing, id, what);
            // A second way for a method that may give null and doesn't say.
            if (r.nullable && nulls == null && !makes && back != c && !taken.contains(name + "OrNull")) {
                taken.add(name + "OrNull");
                method(name + "OrNull", m, fixed, p, r, true, throwing, id, what);
            }
        }

        void method(String name, Executable m, boolean fixed, String[] p, Conv r, boolean may, boolean throwing, int id, String what) {
            String type = r.out + (may ? "?" : ""), take = may ? "j_.orNull { " + r.take + " }" : r.take;
            StringBuilder b = new StringBuilder("\n/// `" + signature(m) + "`\npub " + (fixed ? "static " : "") + "fun " + name + "(" + p[0] + ")");
            if (throwing) b.append(": Result<").append(type).append(", JavaError>");
            else if (r != UNIT) b.append(": ").append(type);
            b.append(" {\nuse j_ = javabridge.begin()\n").append(fixed ? "" : "self.write(j_)\n").append(p[1]);
            b.append("j_.").append(throwing ? "attempt(" : "run(").append(id).append(", ").append(what).append(throwing ? ")?\n" : ")\n");
            if (throwing) b.append("return Ok(").append(r == UNIT ? "()" : take).append(")\n");
            else if (r != UNIT) b.append("return ").append(take).append('\n');
            put(1, b + "}");
        }

        // `close()` of an `AutoCloseable`. When the last reference goes, Dovy
        // calls it too: Java's is called only by the program.
        void closing(Class<?> c, Method m, Map<TypeVariable<?>, Type> map, boolean over) {
            int id = member(c, trimmed ? name(c) : "close", "((" + c.getCanonicalName() + ") in.any()).close();");
            put(1, "\n/// `" + signature(m) + "`. A `use` calls it at the end of its block; an exception of it is a failure.\npub open fun close() {\njavabridge.close(self, " + id + ", "
                    + text(c.getSimpleName() + ".close") + ")\n}");
        }

        void fields(Class<?> c, Map<TypeVariable<?>, Type> map, Set<String> taken, Class<?> up) {
            Field[] all = c.getFields();
            Arrays.sort(all, Comparator.comparing(Field::getName));
            for (Field f : all) {
                if (f.isEnumConstant() || f.isSynthetic()) continue;
                if (f.getDeclaringClass() != c && (bound(f.getDeclaringClass()) || up != null && f.getDeclaringClass().isAssignableFrom(up))) continue;
                Class<?> e = erase(f.getGenericType(), map);
                Conv k = conv(f.getGenericType(), map);
                if (!visible(e)) continue;
                boolean fixed = Modifier.isStatic(f.getModifiers()), last = Modifier.isFinal(f.getModifiers());
                String name = clean(f.getName());
                if (!taken.add(name)) continue;
                String of = fixed ? c.getCanonicalName() : "((" + c.getCanonicalName() + ") in.any())", what = text(c.getSimpleName() + "." + f.getName());
                int id = member(c, name, "var r_ = " + cast(e) + of + "." + f.getName() + "; " + (k.nullable ? "if (r_ == null) out.nil(); else " : "") + k.write.apply("r_"));
                boolean may = k.nullable && !last;
                if (kept) put(1, "\n/// The field `" + f.getName() + "`.\npub " + (fixed ? "static " : "") + "fun " + name + "(): " + k.out + (may ? "?" : "") + " {\nuse j_ = javabridge.begin()\n" + (fixed ? "" : "self.write(j_)\n")
                        + "j_.run(" + id + ", " + what + ")\nreturn " + (may ? "j_.orNull { " + k.take + " }" : k.take) + "\n}");
                String set = "set" + Character.toUpperCase(f.getName().charAt(0)) + f.getName().substring(1);
                if (last || k.in == null || !taken.add(set)) continue;
                int to = member(c, set, (fixed ? "" : "var o_ = (" + c.getCanonicalName() + ") in.any(); ") + (fixed ? c.getCanonicalName() : "o_") + "." + f.getName() + " = " + cast(e) + "(" + (k.nullable ? "in.nil() ? null : " : "") + k.read + ");");
                if (!kept) continue;
                String type = !k.nullable ? k.in : k.in.startsWith("any ") ? "(" + k.in + ")?" : k.in + "?";
                put(1, "\npub " + (fixed ? "static " : "") + "fun " + set + "(x: " + type + ") {\nuse j_ = javabridge.begin()\n" + (fixed ? "" : "self.write(j_)\n")
                        + (k.nullable ? "if x != null {\n" + k.put.apply("x") + "\n} else {\nj_.none()\n}" : k.put.apply("x")) + "\nj_.run(" + to + ", " + what + ")\n}");
            }
        }

        // An object of the interface, whose methods are functions of Dovy.
        void implementation(Class<?> c, String name, Map<TypeVariable<?>, Type> map, Set<String> taken) {
            List<Method> all = wanted(c);
            if (all.isEmpty() || all.size() > 16 || c.isSealed() || taken.contains("new")) return;
            StringBuilder params = new StringBuilder(), puts = new StringBuilder(), body = new StringBuilder("out.o(new " + c.getCanonicalName() + "() { ");
            Set<String> names = new HashSet<>();
            for (int i = 0; i < all.size(); i++) {
                Method m = all.get(i);
                String x = clean(m.getName());
                while (!names.add(x)) x += "_";
                Function f = function(m, map, x, "f" + i + "_");
                if (f == null) return;
                params.append(i > 0 ? ", " : "").append(x).append(": ").append(f.type);
                puts.append("j_.function { j_ ->\n").append(f.wrap).append("\n}\n");
                body.append("final Bridge.Fn f").append(i).append("_ = in.fn(); ").append(f.body).append(' ');
            }
            int id = member(c, "new", body + "});");
            if (!kept) return;
            put(1, "\n/// One whose methods are functions of Dovy. Java may call them from any of its threads.\npub static fun new(" + params + "): " + name + " {\nuse j_ = javabridge.begin()\n" + puts
                    + "j_.run(" + id + ", " + text(c.getSimpleName()) + ")\nreturn " + name + "(j_.takeHeld())\n}");
        }
    }

    // ------------------------------------------- the Java side of the bridge

    static final String BRIDGE = """
package dovy;

import java.lang.foreign.*;
import java.nio.charset.StandardCharsets;
import java.util.*;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.atomic.AtomicLong;

/** What Dovy calls, and calls Dovy. Values cross in memory that the caller gives, in words of 8 bytes. */
public final class Bridge {
    static final MemorySegment ALL = MemorySegment.NULL.reinterpret(Long.MAX_VALUE);
    static final ValueLayout.OfLong WORD = ValueLayout.JAVA_LONG;
    static final ConcurrentHashMap<Long, Object> HELD = new ConcurrentHashMap<>();
    static final ConcurrentHashMap<Long, byte[]> LONG = new ConcurrentHashMap<>();
    static final AtomicLong NEXT = new AtomicLong(1);
    static final java.lang.ref.Cleaner CLEANER = java.lang.ref.Cleaner.create();
    static volatile Dovy dovy;

    /** A function of Dovy's that Java calls. */
    public interface Dovy {
        int call(long fn, long buf, long len, long slots) throws Throwable;
    }

    interface Read<T> {
        T get() throws Throwable;
    }

    interface Write {
        void put(Object o) throws Throwable;
    }

    public static void start(Dovy d) {
        dovy = d;
    }

    static long hold(Object o) {
        long id = NEXT.getAndIncrement();
        HELD.put(id, o);
        return id;
    }

    public static void release(long id) {
        HELD.remove(id);
    }

    /** What to do about a class that the program's Native Image was not told of. */
    static String hint(Throwable e) {
        if (System.getProperty("org.graalvm.nativeimage.imagecode") == null) return "";
        for (Throwable c = e; c != null; c = c.getCause()) {
            if (c.getClass().getSimpleName().matches("ClassNotFoundException|NoClassDefFoundError|NoSuchMethodException|NoSuchFieldException|MissingResourceException|Missing.*RegistrationError")) {
                return "help: a library reaches classes by their names; run the program's development build once with DOVY_JAVA_CONFIG=java-config, which writes them down for the next release\\n";
            }
        }
        return "";
    }

    /** 0 when it is done, 1 when it threw; what it gives is in `buf`, or kept when it takes more than `cap` bytes. */
    public static int call(int member, long buf, long cap) {
        Out out = new Out();
        int status = 0;
        try {
            In in = new In(buf);
            if (member < 64) builtin(member, in, out);
            else Members.call(member, in, out);
        } catch (Throwable e) {
            status = 1;
            out.at = 0;
            out.o(e);
            out.i(e instanceof Exception && !(e instanceof RuntimeException) ? 1 : 0);
            out.s(e.getClass().getName());
            String said = null;
            try {
                said = e.getMessage();
            } catch (Throwable x) {
                // An exception whose message fails has none.
            }
            out.s(said == null ? "" : said);
            java.io.StringWriter trace = new java.io.StringWriter();
            try {
                e.printStackTrace(new java.io.PrintWriter(trace));
            } catch (Throwable x) {
                // Nor a trace.
            }
            out.s(trace + hint(e));
        }
        ALL.set(WORD, buf, out.at);
        if (out.at + 8 <= cap) {
            MemorySegment.copy(out.bytes, 0, ALL, ValueLayout.JAVA_BYTE, buf + 8, out.at);
        } else {
            long id = NEXT.getAndIncrement();
            LONG.put(id, Arrays.copyOf(out.bytes, out.at));
            ALL.set(WORD, buf + 8, id);
        }
        return status;
    }

    public static void fetch(long id, long to) {
        byte[] b = LONG.remove(id);
        MemorySegment.copy(b, 0, ALL, ValueLayout.JAVA_BYTE, to, b.length);
    }

    static void builtin(int member, In in, Out out) throws Throwable {
        if (member == 0) {
            Object name = in.s();
            try {
                out.o(Class.forName((String) name));
            } catch (ClassNotFoundException e) {
                out.nil();
            }
            return;
        }
        Object o = in.any();
        switch (member) {
            case 1 -> out.s(String.valueOf(o));
            case 2 -> out.i(Objects.equals(o, in.any()) ? 1 : 0);
            case 3 -> out.i(o == null ? 0 : o.hashCode());
            case 4 -> out.s(o.getClass().getName());
            case 5 -> {
                if (o instanceof CharSequence || o instanceof Character) out.s(o.toString());
                else out.nil();
            }
            case 6 -> {
                if (o instanceof Long || o instanceof Integer || o instanceof Short || o instanceof Byte) {
                    out.i(1);
                    out.i(((Number) o).longValue());
                } else out.nil();
            }
            case 7 -> {
                if (o instanceof Double || o instanceof Float) {
                    out.i(1);
                    out.d(((Number) o).doubleValue());
                } else out.nil();
            }
            case 8 -> {
                if (o instanceof Boolean b) {
                    out.i(1);
                    out.i(b ? 1 : 0);
                } else out.nil();
            }
            case 9 -> {
                if (o instanceof byte[] b) out.b(b);
                else out.nil();
            }
            case 10 -> {
                if (o instanceof Iterable<?> all) out.list(all, x -> out.held(x));
                else if (o instanceof Object[] all) out.list(Arrays.asList(all), x -> out.held(x));
                else out.nil();
            }
            case 11 -> {
                if (o instanceof Map<?, ?> m) out.map(m, x -> out.held(x), x -> out.held(x));
                else out.nil();
            }
            case 12 -> out.held(o);
            case 13 -> out.i(o == in.any() ? 1 : 0);
            default -> throw new IllegalStateException("no such operation");
        }
    }

    @SuppressWarnings("unchecked")
    static <E extends Throwable> RuntimeException sneak(Throwable e) throws E {
        throw (E) e;
    }

    /** A function of Dovy, which Dovy keeps while Java does. */
    static final class Fn {
        final long id;

        Fn(long id) {
            this.id = id;
            CLEANER.register(this, () -> {
                try {
                    dovy.call(-id, 0, 0, 0);
                } catch (Throwable e) {
                    // The program is ending.
                }
            });
        }

        Back begin() {
            return new Back(id);
        }
    }

    /** A call of a function of Dovy. */
    static final class Back implements AutoCloseable {
        final long id;
        final Out out = new Out();
        long given;

        Back(long id) {
            this.id = id;
        }

        In go() throws Throwable {
            try (Arena arena = Arena.ofConfined()) {
                MemorySegment m = arena.allocate(out.at + 16L, 8);
                MemorySegment.copy(out.bytes, 0, m, ValueLayout.JAVA_BYTE, 16, out.at);
                int status = dovy.call(id, m.address() + 16, out.at, m.address());
                given = m.get(WORD, 0);
                In in = new In(given);
                if (status == 0) return in;
                Object own = in.any();
                String text = in.s();
                if (own instanceof Throwable t) throw t;
                throw new DovyException(text);
            }
        }

        public void close() {
            if (given != 0) {
                try {
                    dovy.call(0, given, 0, 0);
                } catch (Throwable e) {
                    throw sneak(e);
                }
            }
        }
    }

    /** What a call reads. */
    static final class In {
        long at;

        In(long at) {
            this.at = at;
        }

        long i() {
            long v = ALL.get(WORD, at);
            at += 8;
            return v;
        }

        double d() {
            return Double.longBitsToDouble(i());
        }

        boolean nil() {
            if (ALL.get(WORD, at) != -1) return false;
            at += 8;
            return true;
        }

        char c() {
            long v = i();
            if (v > 0xFFFF) throw new IllegalArgumentException("a `char` of Java's holds no character above U+FFFF");
            return (char) v;
        }

        byte[] b() {
            int n = (int) i();
            byte[] b = new byte[n];
            MemorySegment.copy(ALL, ValueLayout.JAVA_BYTE, at, b, 0, n);
            at += n + 7L & ~7L;
            return b;
        }

        String s() {
            return new String(b(), StandardCharsets.UTF_8);
        }

        java.time.Duration duration() {
            return java.time.Duration.ofNanos(i());
        }

        Object any() {
            if (nil()) return null;
            int tag = (int) i();
            return switch (tag) {
                case 1 -> {
                    long id = i();
                    Object o = HELD.get(id);
                    if (o == null) throw new IllegalStateException("the Java object was closed");
                    yield o;
                }
                case 2 -> s();
                case 3 -> i();
                case 4 -> (int) i();
                case 5 -> d();
                case 6 -> i() != 0;
                case 7 -> {
                    int n = (int) i();
                    ArrayList<Object> all = new ArrayList<>(n);
                    for (int k = 0; k < n; k++) all.add(any());
                    yield all;
                }
                case 8 -> b();
                case 9 -> {
                    int n = (int) i();
                    LinkedHashMap<Object, Object> all = new LinkedHashMap<>();
                    for (int k = 0; k < n; k++) all.put(any(), any());
                    yield all;
                }
                case 10 -> (float) d();
                case 11 -> Members.constant((int) i(), (int) i());
                default -> throw new IllegalStateException("a value of no known kind");
            };
        }

        Fn fn() {
            return new Fn(i());
        }

        <T> T box(Read<T> read) throws Throwable {
            i();
            return read.get();
        }

        <T> List<T> list(Read<T> read) throws Throwable {
            int n = (int) i();
            ArrayList<T> all = new ArrayList<>(n);
            for (int k = 0; k < n; k++) all.add(read.get());
            return all;
        }

        <T> Set<T> set(Read<T> read) throws Throwable {
            return new LinkedHashSet<>(list(read));
        }

        <T> T[] array(T[] none, Read<T> read) throws Throwable {
            return list(read).toArray(none);
        }

        <K, V> Map<K, V> map(Read<K> key, Read<V> value) throws Throwable {
            int n = (int) i();
            LinkedHashMap<K, V> all = new LinkedHashMap<>();
            for (int k = 0; k < n; k++) {
                K x = key.get();
                all.put(x, value.get());
            }
            return all;
        }

        long[] longs() {
            long[] a = new long[(int) i()];
            for (int k = 0; k < a.length; k++) a[k] = i();
            return a;
        }

        int[] ints() {
            int[] a = new int[(int) i()];
            for (int k = 0; k < a.length; k++) a[k] = (int) i();
            return a;
        }

        short[] shorts() {
            short[] a = new short[(int) i()];
            for (int k = 0; k < a.length; k++) a[k] = (short) i();
            return a;
        }

        double[] doubles() {
            double[] a = new double[(int) i()];
            for (int k = 0; k < a.length; k++) a[k] = d();
            return a;
        }

        float[] floats() {
            float[] a = new float[(int) i()];
            for (int k = 0; k < a.length; k++) a[k] = (float) d();
            return a;
        }

        boolean[] booleans() {
            boolean[] a = new boolean[(int) i()];
            for (int k = 0; k < a.length; k++) a[k] = i() != 0;
            return a;
        }
    }

    /** What a call gives. */
    static final class Out {
        byte[] bytes = new byte[256];
        int at;

        void room(int more) {
            if (at + more > bytes.length) bytes = Arrays.copyOf(bytes, Math.max(bytes.length * 2, at + more));
        }

        void i(long v) {
            room(8);
            for (int k = 0; k < 8; k++) bytes[at + k] = (byte) (v >> 8 * k);
            at += 8;
        }

        void d(double v) {
            i(Double.doubleToRawLongBits(v));
        }

        void nil() {
            i(-1);
        }

        void b(byte[] b) {
            i(b.length);
            int size = b.length + 7 & ~7;
            room(size);
            System.arraycopy(b, 0, bytes, at, b.length);
            at += size;
        }

        void s(String s) {
            b(s.getBytes(StandardCharsets.UTF_8));
        }

        void o(Object o) {
            i(hold(o));
        }

        void held(Object o) {
            if (o == null) nil();
            else o(o);
        }

        void duration(java.time.Duration d) {
            i(d.toNanos());
        }

        void list(Iterable<?> all, Write item) throws Throwable {
            int from = at;
            i(0);
            long n = 0;
            for (Object o : all) {
                item.put(o);
                n++;
            }
            int end = at;
            at = from;
            i(n);
            at = end;
        }

        void map(Map<?, ?> all, Write key, Write value) throws Throwable {
            List<Map.Entry<?, ?>> entries = new ArrayList<>(all.entrySet());
            i(entries.size());
            for (var e : entries) {
                key.put(e.getKey());
                value.put(e.getValue());
            }
        }

        void opt(Optional<?> o, Write item) throws Throwable {
            if (o.isPresent()) item.put(o.get());
            else nil();
        }
    }
}
""";

    static final String FAILURE = """
package dovy;

/** A failure of a Dovy function that Java called. */
public final class DovyException extends RuntimeException {
    public DovyException(String message) {
        super(message);
    }
}
""";

    // In a JVM: Dovy starts it and calls `start` once by JNI; what follows
    // goes through pointers to functions, which is faster and attaches the
    // calling threads by itself.
    static final String IN_A_JVM = """
package dovy;

import java.lang.foreign.*;
import java.lang.invoke.*;

public final class Jvm {
    public static void start(long slots) throws Throwable {
        Linker linker = Linker.nativeLinker();
        MemorySegment at = MemorySegment.ofAddress(slots).reinterpret(40);
        ValueLayout.OfLong word = ValueLayout.JAVA_LONG;
        ValueLayout.OfInt small = ValueLayout.JAVA_INT;
        MethodHandle back = linker.downcallHandle(MemorySegment.ofAddress(at.get(word, 0)), FunctionDescriptor.of(small, word, word, word, word));
        Bridge.start((fn, buf, len, out) -> (int) back.invokeExact(fn, buf, len, out));
        MethodHandles.Lookup own = MethodHandles.lookup();
        MethodHandle call = own.findStatic(Bridge.class, "call", MethodType.methodType(int.class, int.class, long.class, long.class));
        MethodHandle release = own.findStatic(Bridge.class, "release", MethodType.methodType(void.class, long.class));
        MethodHandle fetch = own.findStatic(Bridge.class, "fetch", MethodType.methodType(void.class, long.class, long.class));
        at.set(word, 8, linker.upcallStub(call, FunctionDescriptor.of(small, small, word, word), Arena.global()).address());
        at.set(word, 16, linker.upcallStub(release, FunctionDescriptor.ofVoid(word), Arena.global()).address());
        at.set(word, 24, linker.upcallStub(fetch, FunctionDescriptor.ofVoid(word, word), Arena.global()).address());
    }
}
""";

    static final String COMPILED = """
package dovy;

import org.graalvm.nativeimage.IsolateThread;
import org.graalvm.nativeimage.c.function.*;

public final class Compiled {
    interface Back extends CFunctionPointer {
        @InvokeCFunctionPointer
        int invoke(long fn, long buf, long len, long slots);
    }

    static final class Pointer implements Bridge.Dovy {
        final Back back;

        Pointer(Back back) {
            this.back = back;
        }

        public int call(long fn, long buf, long len, long out) {
            return back.invoke(fn, buf, len, out);
        }
    }

    @CEntryPoint(name = "dovy_java_start")
    static void start(IsolateThread thread, Back back) {
        Bridge.start(new Pointer(back));
    }

    @CEntryPoint(name = "dovy_java_call")
    static int call(IsolateThread thread, int member, long buf, long cap) {
        return Bridge.call(member, buf, cap);
    }

    @CEntryPoint(name = "dovy_java_release")
    static void release(IsolateThread thread, long id) {
        Bridge.release(id);
    }

    @CEntryPoint(name = "dovy_java_fetch")
    static void fetch(IsolateThread thread, long id, long to) {
        Bridge.fetch(id, to);
    }
}
""";

    // ------------------------------------------------- what a program runs

    // `kind` is `dev`, a JVM of the JDK that is here; `jvm`, a runtime made
    // for the program beside it; or `native`, a library of the program's
    // own. `out` has what `bind` wrote, `to` is the folder to fill.
    static final class Build {
        static void run() throws Exception {
            Path out = Path.of(one("out")), to = Path.of(one("to"));
            String kind = one("kind");
            boolean compiled = kind.equals("native");
            List<String> jars = Files.readAllLines(out.resolve("classpath"));
            Path src = out.resolve("bridge/dovy"), classes = out.resolve("classes");
            write(src.resolve("DovyException.java"), FAILURE);
            Files.deleteIfExists(src.resolve(compiled ? "Jvm.java" : "Compiled.java"));
            write(src.resolve(compiled ? "Compiled.java" : "Jvm.java"), compiled ? COMPILED : IN_A_JVM);
            Path home = Path.of(System.getProperty("java.home"));
            StringBuilder state = new StringBuilder(kind + "\n" + home + "\n" + System.getProperty("java.class.path") + "\n" + String.join("\n", jars) + "\n" + to + "\n");
            for (String w : List.of("option", "native")) for (String[] o : asked(w)) state.append(o[1]).append('\n');
            MessageDigest all = MessageDigest.getInstance("SHA-256");
            List<Path> files;
            try (Stream<Path> s = Files.list(src)) {
                files = s.filter(p -> p.toString().endsWith(".java")).sorted().toList();
            }
            for (Path f : files) all.update(Files.readAllBytes(f));
            for (String j : jars) state.append(Files.getLastModifiedTime(Path.of(j))).append('\n');
            Path config = Path.of(one("config"));
            if (compiled && !one("config").isEmpty() && Files.isDirectory(config)) {
                try (Stream<Path> s = Files.walk(config)) {
                    for (Path p : s.filter(Files::isRegularFile).sorted().toList()) all.update(Files.readAllBytes(p));
                }
            }
            state.append(hex(all.digest()));
            Path stamp = to.resolve("made");
            if (Files.isRegularFile(stamp) && Files.readString(stamp).equals(state.toString()) && (!kind.equals("dev") || Files.isDirectory(classes))) return;
            clear(classes);
            Files.createDirectories(classes);
            List<String> javac = new ArrayList<>(List.of("-d", classes.toString(), "-proc:none", "-nowarn", "-g:source", "-Xmaxerrs", "20", "-encoding", "UTF-8"));
            if (!jars.isEmpty()) javac.addAll(List.of("-cp", String.join(File.pathSeparator, jars)));
            for (Path f : files) javac.add(f.toString());
            StringWriter said = new StringWriter();
            var tool = java.util.spi.ToolProvider.findFirst("javac").orElseThrow(() -> new Problem("the Java at " + home + " has no compiler: a JDK is needed, not a JRE"));
            if (tool.run(new PrintWriter(said), new PrintWriter(said), javac.toArray(String[]::new)) != 0) {
                throw new Problem("the bridge to the Java libraries does not compile:\n" + said);
            }
            Files.deleteIfExists(stamp);
            StringBuilder conf = new StringBuilder();
            for (String[] o : asked("option")) conf.append("option\t").append(o[1]).append('\n');
            Files.createDirectories(to);
            switch (kind) {
                case "dev" -> {
                    conf.append("jvm\t").append(library(home)).append('\n').append("class\t").append(classes).append('\n');
                    for (String j : jars) conf.append("class\t").append(j).append('\n');
                }
                case "jvm" -> {
                    clear(to);
                    Files.createDirectories(to);
                    pack(classes, to.resolve("bridge.jar"));
                    conf.append("class\tbridge.jar\n");
                    Set<String> names = new HashSet<>(Set.of("bridge.jar"));
                    for (String j : jars) {
                        Path from = Path.of(j);
                        String name = from.getFileName().toString();
                        while (!names.add(name)) name = "_" + name;
                        if (Files.isDirectory(from)) pack(from, to.resolve(name += ".jar"));
                        else Files.copy(from, to.resolve(name));
                        conf.append("class\t").append(name).append('\n');
                    }
                    Path runtime = to.resolve("runtime");
                    link(home, jars, classes, runtime);
                    conf.append("jvm\t").append(to.relativize(library(runtime))).append('\n');
                }
                case "native" -> {
                    clear(to);
                    Files.createDirectories(to);
                    conf.append("native\t").append(compile(home, jars, classes, to, config)).append('\n');
                }
                default -> throw new Problem("no such kind: " + kind);
            }
            write(to.resolve("java.conf"), conf.toString());
            write(stamp, state.toString());
        }

        static Path library(Path home) {
            for (String p : List.of("lib/server/libjvm.so", "lib/server/libjvm.dylib", "bin/server/jvm.dll")) {
                if (Files.isRegularFile(home.resolve(p))) return home.resolve(p);
            }
            throw new Problem("the Java at " + home + " has no server JVM");
        }

        static void pack(Path classes, Path jar) throws IOException {
            try (JarOutputStream out = new JarOutputStream(Files.newOutputStream(jar)); Stream<Path> all = Files.walk(classes)) {
                for (Path p : all.filter(Files::isRegularFile).sorted().toList()) {
                    JarEntry e = new JarEntry(classes.relativize(p).toString().replace(File.separatorChar, '/'));
                    e.setTime(0);
                    out.putNextEntry(e);
                    Files.copy(p, out);
                }
            }
        }

        // A Java runtime with only the modules that the jars use.
        static void link(Path home, List<String> jars, Path classes, Path to) throws Exception {
            StringWriter said = new StringWriter();
            var jdeps = java.util.spi.ToolProvider.findFirst("jdeps").orElseThrow();
            List<String> args = new ArrayList<>(List.of("--ignore-missing-deps", "--multi-release", "" + Runtime.version().feature(), "--print-module-deps"));
            if (!jars.isEmpty()) args.addAll(List.of("--class-path", String.join(File.pathSeparator, jars)));
            args.add("--recursive");
            args.add(classes.toString());
            args.addAll(jars);
            StringWriter wrong = new StringWriter();
            int status = jdeps.run(new PrintWriter(said), new PrintWriter(wrong), args.toArray(String[]::new));
            String modules = said.toString().strip().lines().filter(l -> l.matches("[a-z0-9.,]+")).reduce((a, b) -> b).orElse("");
            if (status != 0 || modules.isEmpty()) modules = "java.se";
            // Reached by name, not by a class: TLS with elliptic curves,
            // and names of character sets and languages.
            modules += ",jdk.crypto.ec,jdk.charsets,jdk.zipfs";
            StringWriter jlinked = new StringWriter();
            var jlink = java.util.spi.ToolProvider.findFirst("jlink").orElseThrow(() -> new Problem("the JDK at " + home + " has no jlink"));
            if (jlink.run(new PrintWriter(jlinked), new PrintWriter(jlinked), "--add-modules", modules, "--strip-debug", "--no-header-files", "--no-man-pages",
                    "--compress", "zip-6", "--output", to.toString()) != 0) {
                throw new Problem("jlink cannot make the program's Java runtime:\n" + jlinked);
            }
        }

        static String compile(Path home, List<String> jars, Path classes, Path to, Path config) throws Exception {
            boolean windows = File.separatorChar == '\\';
            Path tool = home.resolve(windows ? "bin/native-image.cmd" : "bin/native-image");
            if (!Files.isRegularFile(tool)) {
                throw new Problem("the Java at " + home + " has no Native Image, which compiles a release's Java libraries: use the JDK that dovy fetches (`jdk = \"25\"` in [java]), or run them in a JVM with `mode = \"jvm\"`");
            }
            List<String> cp = new ArrayList<>(List.of(classes.toString()));
            cp.addAll(jars);
            List<String> cmd = new ArrayList<>(List.of(tool.toString(), "--shared", "--no-fallback", "-o", "libdovyjava", "-cp", String.join(File.pathSeparator, cp),
                    "--enable-native-access=ALL-UNNAMED",
                    // For any processor of the kind, and with every character set, as in a JVM.
                    "-march=compatibility", "-H:+UnlockExperimentalVMOptions", "-H:+AddAllCharsets"));
            // A Dovy thread keeps 64 KB of its stack back for the report of an
            // overflow, where the system stops the program: Java stops before.
            if (windows) cmd.add("-H:StackYellowZoneSize=131072");
            if (!one("config").isEmpty() && Files.isDirectory(config)) cmd.add("-H:ConfigurationFileDirectories=" + config);
            for (String[] o : asked("native")) cmd.add(o[1]);
            Path log = to.resolve("native-image.log");
            Process p = new ProcessBuilder(cmd).directory(to.toFile()).redirectErrorStream(true).redirectOutput(log.toFile()).start();
            if (p.waitFor() != 0) {
                List<String> lines = Files.readAllLines(log);
                List<String> why = lines.stream().filter(l -> l.matches("(Error|Fatal|Caused by|Detailed message).*") || l.contains("rror: ") || l.startsWith("> ")).distinct().limit(20).toList();
                throw new Problem("Native Image cannot compile the Java libraries (" + log + "):\n" + String.join("\n", why)
                        + "\nhelp: a library that makes classes while it runs needs a JVM: `mode = \"jvm\"` in [java]");
            }
            Files.delete(log);
            String library = null;
            try (Stream<Path> made = Files.list(to)) {
                for (Path f : made.toList()) {
                    String n = f.getFileName().toString();
                    if (n.matches("libdovyjava\\.(so|dylib|dll)")) library = n;
                    else if (n.endsWith(".h") || n.endsWith(".lib")) Files.delete(f);
                }
            }
            if (library == null) throw new Problem("Native Image gave no library");
            return library;
        }
    }
}
