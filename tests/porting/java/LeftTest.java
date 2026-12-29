import static org.assertj.core.api.Assertions.*;
import org.junit.jupiter.api.*;

class LeftTest {
    private final Cart cart = new Cart();

    @BeforeEach
    void setUp() { cart.clear(); }

    @ParameterizedTest
    @ValueSource(ints = {1, 2})
    void counts(int n) {
        cart.add(new Line("A-1", n));
        assertThat(cart.getLines()).hasSize(1);
        assertThat(cart.getLines()).usingElementComparator(bySku).contains(line);
        assertThat(cart.getTotal()).isEqualTo((long) n);
        if (n > 1) {
            assertThat(n).isEven(); /* a comment */
        } else if (n == 1) {
            assertEquals(1, n);
        } else {
            fail("never");
        }
        int tries = 0;
        while (tries < 3) {
            tries++;
        }
        final Cart other = new Cart();
        try (var file = open()) {
            assertNotSame(other, cart);
        }
    }

    @Test
    @Disabled("not yet")
    void later() throws Exception {
        String price = "$5";
        assertThat(price).isEqualTo("\\$5").hasSizeBetween(1, 2);
    }
}
