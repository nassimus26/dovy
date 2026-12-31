// Copyright (c) 2026 Nassim MOUALEK
// SPDX-License-Identifier: MIT OR Apache-2.0

// append in Java at its best: the pieces appended to one StringBuilder, and
// the sevens counted over its bytes in a loop that the JIT compiles to vectors.

class Main {
    public static void main(String[] args) {
        int size = args.length > 0 ? Integer.parseInt(args[0]) : 1000;
        StringBuilder b = new StringBuilder();
        for (int i = 0; i < size; i++) {
            b.append('x').append(i).append(',');
        }
        byte[] text = b.toString().getBytes(java.nio.charset.StandardCharsets.ISO_8859_1);
        int sevens = 0;
        for (byte c : text) sevens += c == '7' ? 1 : 0;
        System.out.println(text.length + " " + sevens);
    }
}
