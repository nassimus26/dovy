package shop;

import static org.assertj.core.api.Assertions.*;
import static org.hamcrest.MatcherAssert.assertThat;
import static org.hamcrest.Matchers.*;
import static org.junit.jupiter.api.Assertions.*;

class CartTest {
    @Test
    @DisplayName("adds up")
    void addsUp() {
        // JUnit
        assertEquals(150, cart().getTotal());
        assertEquals(0.5f, cart().rate(), 1e-3);
        assertEquals("a$b", name("a$b"), "the \"name\"");
        assertTrue(cart().getTotal() > 100 && !cart().isEmpty());
        assertFalse(cart().isEmpty() || false, "empty");
        assertNull(find("x"));
        assertNotNull(find("A-1"));
        assertArrayEquals(new int[] {1, 2}, numbers());
        assertAll("cart",
            () -> assertEquals(2, cart().getLines().size()),
            () -> assertNotEquals(3, cart().getLines().size()));
        assertThrows(IndexOutOfBoundsException.class, () -> numbers().get(9));
        NotFound e = assertThrows(NotFound.class, () -> repo(9));
        assertEquals("no 9", e.getMessage());
        assertDoesNotThrow(() -> repo(1));
        assertInstanceOf(Cart.class, cart());
    }

    @Test @Tag("lines")
    void lines() {
        assertThat(cart().getLines()).hasSize(2).extracting(Line::getSku).containsExactly("A-1", "B-2");
        assertThat(cart().getLines()).extracting("sku", "qty").contains(tuple("A-1", 2));
        assertThat(cart().getLines()).allMatch(l -> l.getQty() > 0).filteredOn(l -> l.getQty() == 2).hasSize(1);
        assertThat(cart().getLines()).allSatisfy(line -> {
            assertThat(line.getSku()).isNotBlank();
            assertThat(line.getQty()).as("quantity").isPositive();
        });
        assertThat(name("Dovy")).startsWith("Do").matches("[A-Z].*").containsPattern("ov").isEqualToIgnoringCase("DOVY");
        assertThat(ratio()).isCloseTo(0.33, within(0.01));
        assertThat(find("A-1")).isNotNull().isEqualTo("A-1");
        assertThat(Map.of("a", 1, "b", 2)).containsKey("a").containsEntry("b", 2).hasSize(2);
        assertThat(cart()).usingRecursiveComparison().ignoringFields("id").ignoringCollectionOrder().isEqualTo(cart());
        assertThatThrownBy(() -> repo(9)).isInstanceOf(NotFound.class).hasMessage("no 9").hasMessageContaining("9");
        assertThatThrownBy(() -> numbers().get(9)).isInstanceOf(IndexOutOfBoundsException.class).hasMessageContaining("index");
        assertThatExceptionOfType(NotFound.class).isThrownBy(() -> repo(9)).withMessage("no 9");
        assertThatCode(() -> repo(1)).doesNotThrowAnyException();
        assertThat(Duration.ofSeconds(5)).isGreaterThan(Duration.ofMillis(10L));
        for (int n : numbers()) {
            assertThat(n).isBetween(1, 2);
        }
    }

    @Test
    void hamcrest() {
        assertThat(cart().getTotal(), is(150));
        assertThat("total", cart().getTotal(), allOf(greaterThan(100), lessThanOrEqualTo(200)));
        assertThat(numbers(), hasItem(greaterThan(1)));
        assertThat(numbers(), everyItem(is(not(equalTo(7)))));
        assertThat(numbers(), containsInAnyOrder(2, 1));
        assertThat(name("abc"), not(containsString("z")));
        assertThat(find("x"), is(nullValue()));
        assertThat(ratio(), closeTo(0.33, 0.01));
    }

    @Test
    void gathered() {
        SoftAssertions softly = new SoftAssertions();
        softly.assertThat(cart().getTotal()).isEqualTo(150);
        softly.assertThat(name("a")).isEqualTo("a");
        softly.assertAll();
        SoftAssertions.assertSoftly(s -> {
            s.assertThat(1).isOdd();
            s.assertThat(cart().getTotal() > 1 ? "yes" : "no").isEqualTo("yes");
        });
    }

    @Nested
    class WhenEmpty {
        @Test
        void hasNoLines() {
            assertThat(new Cart(new ArrayList<Line>()).getLines()).isEmpty();
        }
    }
}
