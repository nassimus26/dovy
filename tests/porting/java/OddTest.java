import org.junit.Assert;
import static org.hamcrest.Matchers.*;
@DisplayName("Odd \"things\"")
public class OddTest extends Base<Map<String, List<Integer>>> implements A {
    static { init(); }
    private int[] xs = {1, 2, 3}, ys = new int[4];
    /** doc { ( " */
    @Test(expected = NotFound.class)
    public void old() throws Exception {
        Assert.assertEquals("msg", 1L, x.getSize());
        Assert.assertEquals(1.5f, y(), 0.1e+2);
        assertThat("reason", xs[0], is(not(equalTo(0x1F))));
        assertThat(list, hasItem(greaterThan(1)));
        assertThat(list, either(is(1)).or(is(2)));
        assertThat(m).isEqualTo('c').extracting("a", "b.c", X::getName, Foo::new, this::go).contains(tuple(1, "é$x\u00e9\0\'"));
        Map<String, List<Integer>> all = new HashMap<>();
        all.put("x", List.of(1, 2));
        all = null;
        x++;
        assertThatThrownBy(() -> { a(); return b(); }).hasMessage("""
            a "text" $block
            """).hasNoCause();
        assertThatThrownBy(() -> { a(); return b(); }).hasMessage("no");
        assertThat(l).allMatch(v -> v.a.v > 1 && "v".equals(v)).anyMatch((String s) -> s.length() == Duration.ofSeconds(5L));
        do { foo(); } while (true);
        for (int i = 0; i < 3; i++) { assertTrue(i < 3 ? true : false); }
        for (final var e : m.entrySet()) if (e == null) return;
        switch (x) { case 1: assertTrue(true); break; default: }
        assertThat(o instanceof String).isTrue();
        assertThat((String) o).isEmpty();
        assertThat((o)).isEmpty();
        assertThat(new Foo() { int x; }).isNull();
        Runnable r = () -> { go(); };
        if (a) { b(); } // end
        else c();
        if (a) { b(); } else { c(); }
        if (a) { b(); } else while (x) { c(); }
        String[] s = new String[] {"a", "b"};
        assertThat(s).hasSize(2)
    }
    @interface Q { int v() default 1; }
    enum E { A, B; void m() {} }
    @Nested @DisplayName("In")
    class In { @Test @Tags({@Tag("a"), @Tag("b")}) void t() { assertAll(() -> assertTrue(a, "x"), () -> { assertNull(b); assertNull(c); }); } @Nested class Deep { @RepeatedTest(3) void d(){} } }
}
