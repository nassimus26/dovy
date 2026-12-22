// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

package dev.dovy.gradle;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * The Kotlin interface of a Dovy library (spec 23.1, 18.5): from the C header
 * dovy writes for its {@code @Export} functions, a Kotlin {@code object} whose
 * {@code external} functions Kotlin calls directly, and the JNI glue in C that
 * implements them by calling the library. Strings are converted by the glue,
 * on the calling Java thread (a Dovy function C calls runs on a thread of
 * Dovy's, where a JNIEnv may not be used).
 *
 * <p>C types and their Kotlin types: {@code bool} Boolean; 8, 16, 32 and 64-bit
 * integers Byte, Short, Int and Long (an unsigned integer is passed as the
 * signed one of its size: {@code UInt.toInt()} gives it); {@code float} Float;
 * {@code double} Double; a {@code const char *} parameter String; any other
 * pointer Long, its address. A function with a type outside these (a
 * {@code @Layout(C)} value, a returned {@code const char *}, whose owner the
 * header does not say) is left out, and a comment in the Kotlin file says so.
 * The Dovy-UI shell's own entry points ({@code dovy_shell_*},
 * {@code dovy_android_main}) are left out.
 */
final class KotlinInterface {
    private KotlinInterface() {}

    /** A C type and how it crosses: its Kotlin type, its JNI type. */
    record Type(String c, String kotlin, String jni) {
        boolean text() {
            return kotlin.equals("String");
        }

        boolean pointer() {
            return kotlin.equals("Long") && c.endsWith("*");
        }
    }

    record Param(Type type, String name) {}

    record Function(String c, String kotlin, Type result, List<Param> params) {}

    /** The header's functions, and the declarations left out with why. */
    record Parsed(List<Function> functions, List<String> skipped) {}

    static final Map<String, Type> SCALARS = Map.ofEntries(
            Map.entry("bool", new Type("bool", "Boolean", "jboolean")),
            Map.entry("int8_t", new Type("int8_t", "Byte", "jbyte")),
            Map.entry("uint8_t", new Type("uint8_t", "Byte", "jbyte")),
            Map.entry("int16_t", new Type("int16_t", "Short", "jshort")),
            Map.entry("uint16_t", new Type("uint16_t", "Short", "jshort")),
            Map.entry("int32_t", new Type("int32_t", "Int", "jint")),
            Map.entry("uint32_t", new Type("uint32_t", "Int", "jint")),
            Map.entry("int64_t", new Type("int64_t", "Long", "jlong")),
            Map.entry("uint64_t", new Type("uint64_t", "Long", "jlong")),
            Map.entry("float", new Type("float", "Float", "jfloat")),
            Map.entry("double", new Type("double", "Double", "jdouble")));

    static final Type VOID = new Type("void", "Unit", "void");

    private static final Pattern DECL = Pattern.compile("^\\s*([A-Za-z_][\\w\\s]*?[\\s*]+)([A-Za-z_]\\w*)\\s*\\(([^)]*)\\)\\s*;\\s*$");

    // The C type `text` (spaces normalized), as a parameter or a result.
    static Type type(String text, boolean result) {
        String t = text.trim().replaceAll("\\s+", " ").replaceAll("\\s*\\*", " *").trim();
        if (t.equals("void")) {
            return result ? VOID : null;
        }
        Type s = SCALARS.get(t);
        if (s != null) {
            return s;
        }
        if (t.endsWith("*")) {
            boolean chars = t.equals("const char *") || t.equals("char *");
            if (chars && !result) {
                return new Type(t, "String", "jstring");
            }
            if (chars) {
                return null;
            }
            return new Type(t, "Long", "jlong");
        }
        return null;
    }

    static boolean shellsOwn(String name) {
        return name.startsWith("dovy_shell_") || name.equals("dovy_android_main");
    }

    static Parsed parse(String header, String library) {
        List<Function> functions = new ArrayList<>();
        List<String> skipped = new ArrayList<>();
        for (String line : header.split("\n")) {
            Matcher m = DECL.matcher(line);
            if (!m.matches() || line.trim().startsWith("#") || line.contains("typedef")) {
                continue;
            }
            String name = m.group(2);
            if (shellsOwn(name)) {
                continue;
            }
            Type result = type(m.group(1), true);
            List<Param> params = new ArrayList<>();
            boolean ok = result != null;
            String list = m.group(3).trim();
            if (ok && !list.isEmpty() && !list.equals("void")) {
                int i = 0;
                for (String p : list.split(",")) {
                    Matcher pm = Pattern.compile("^(.*?[\\s*])([A-Za-z_]\\w*)$").matcher(p.trim());
                    Type t = pm.matches() ? type(pm.group(1), false) : null;
                    if (t == null) {
                        ok = false;
                        break;
                    }
                    params.add(new Param(t, kotlinSafe(pm.group(2), i++)));
                }
            }
            if (!ok) {
                skipped.add(line.trim());
                continue;
            }
            functions.add(new Function(name, kotlinName(name, library), result, params));
        }
        return new Parsed(functions, skipped);
    }

    static final List<String> KOTLIN_WORDS = List.of("as", "break", "class", "continue", "do", "else", "false", "for",
            "fun", "if", "in", "interface", "is", "null", "object", "package", "return", "super", "this", "throw",
            "true", "try", "typealias", "typeof", "val", "var", "when", "while");

    private static String kotlinSafe(String name, int i) {
        return KOTLIN_WORDS.contains(name) ? name + "_" : name.isEmpty() ? "p" + i : name;
    }

    /** {@code calc_lib_add} of the library {@code calc_lib} → {@code add}; {@code calc_tick} → {@code calcTick}. */
    static String kotlinName(String c, String library) {
        String rest = c.startsWith(library + "_") ? c.substring(library.length() + 1) : c;
        StringBuilder b = new StringBuilder();
        boolean up = false;
        for (char ch : rest.toCharArray()) {
            if (ch == '_') {
                up = b.length() > 0;
            } else {
                b.append(up ? Character.toUpperCase(ch) : ch);
                up = false;
            }
        }
        String n = b.toString();
        return KOTLIN_WORDS.contains(n) ? n + "_" : n;
    }

    /** {@code calc_lib} → {@code CalcLib}. */
    static String objectName(String library) {
        String camel = kotlinName(library, "");
        return Character.toUpperCase(camel.charAt(0)) + camel.substring(1);
    }

    /** The name JNI gives a native of the class {@code pkg.cls}: '_' becomes "_1", '.' becomes '_'. */
    static String jniName(String pkg, String cls, String method) {
        return "Java_" + mangle(pkg).replace('.', '_') + "_" + mangle(cls) + "_" + mangle(method);
    }

    private static String mangle(String s) {
        StringBuilder b = new StringBuilder();
        for (char c : s.toCharArray()) {
            if (c == '_') {
                b.append("_1");
            } else if (c < 128) {
                b.append(c);
            } else {
                b.append(String.format("_0%04x", (int) c));
            }
        }
        return b.toString();
    }

    /** The glue library's name: {@code lib<name>_kt.so}. */
    static String glueLibrary(String library) {
        return library + "_kt";
    }

    static String kotlin(Parsed p, String pkg, String library) {
        String obj = objectName(library);
        StringBuilder b = new StringBuilder();
        b.append("// The Kotlin interface of the Dovy library lib").append(library).append(".so, generated by the\n");
        b.append("// Gradle plugin dev.dovy.android from its @Export functions. Do not edit: it is\n");
        b.append("// written again at each build.\n");
        b.append("package ").append(pkg).append("\n\n");
        b.append("object ").append(obj).append(" {\n");
        b.append("    init {\n");
        b.append("        System.loadLibrary(\"").append(library).append("\")\n");
        b.append("        System.loadLibrary(\"").append(glueLibrary(library)).append("\")\n");
        b.append("    }\n");
        for (Function f : p.functions()) {
            b.append("\n    /** `").append(f.c()).append("` of the library. */\n");
            b.append("    @JvmStatic external fun ").append(f.kotlin()).append("(");
            for (int i = 0; i < f.params().size(); i++) {
                Param a = f.params().get(i);
                b.append(i > 0 ? ", " : "").append(a.name()).append(": ").append(a.type().kotlin());
            }
            b.append(")");
            if (!f.result().kotlin().equals("Unit")) {
                b.append(": ").append(f.result().kotlin());
            }
            b.append("\n");
        }
        if (!p.skipped().isEmpty()) {
            b.append("\n    // Left out, their types do not cross to Kotlin yet:\n");
            for (String s : p.skipped()) {
                b.append("    //   ").append(s).append("\n");
            }
        }
        b.append("}\n");
        return b.toString();
    }

    static String glue(Parsed p, String pkg, String library, String header) {
        String obj = objectName(library);
        StringBuilder b = new StringBuilder();
        b.append("// The JNI glue of the Kotlin interface of lib").append(library).append(".so, generated by the\n");
        b.append("// Gradle plugin dev.dovy.android. Do not edit.\n\n");
        b.append("#include <jni.h>\n#include <stdint.h>\n#include \"").append(header).append("\"\n");
        for (Function f : p.functions()) {
            String ret = f.result().jni();
            b.append("\nJNIEXPORT ").append(ret).append(" JNICALL ").append(jniName(pkg, obj, f.kotlin()))
                    .append("(JNIEnv *env, jclass cls");
            for (Param a : f.params()) {
                b.append(", ").append(a.type().jni()).append(" ").append(a.name());
            }
            b.append(") {\n    (void)env;\n    (void)cls;\n");
            for (Param a : f.params()) {
                if (a.type().text()) {
                    b.append("    const char *").append(a.name()).append("_c = ").append(a.name())
                            .append(" ? (*env)->GetStringUTFChars(env, ").append(a.name()).append(", NULL) : NULL;\n");
                }
            }
            StringBuilder call = new StringBuilder(f.c()).append("(");
            for (int i = 0; i < f.params().size(); i++) {
                Param a = f.params().get(i);
                call.append(i > 0 ? ", " : "");
                if (a.type().text()) {
                    call.append("(").append(a.type().c()).append(")").append(a.name()).append("_c");
                } else if (a.type().pointer()) {
                    call.append("(").append(a.type().c()).append(")(intptr_t)").append(a.name());
                } else {
                    call.append("(").append(a.type().c()).append(")").append(a.name());
                }
            }
            call.append(")");
            boolean returns = !ret.equals("void");
            if (returns) {
                String cast = f.result().pointer() ? "(jlong)(intptr_t)" : "(" + ret + ")";
                b.append("    ").append(ret).append(" r = ").append(cast).append(call).append(";\n");
            } else {
                b.append("    ").append(call).append(";\n");
            }
            for (Param a : f.params()) {
                if (a.type().text()) {
                    b.append("    if (").append(a.name()).append("_c) (*env)->ReleaseStringUTFChars(env, ")
                            .append(a.name()).append(", ").append(a.name()).append("_c);\n");
                }
            }
            if (returns) {
                b.append("    return r;\n");
            }
            b.append("}\n");
        }
        return b.toString();
    }
}
