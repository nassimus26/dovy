import static com.google.common.truth.Truth.assertThat;
import static com.google.common.truth.Truth.assertWithMessage;
import org.junit.Assert;
import org.junit.Test;

public class TruthTest {
    @Test
    public void lists() {
        assertThat(numbers()).containsExactly(1, 2).inOrder();
        assertThat(numbers()).containsExactly(2, 1);
        assertThat(numbers()).containsNoneOf(4, 5);
        assertThat(ratio()).isWithin(0.01).of(0.33);
        assertWithMessage("the total").that(cart().getTotal()).isAtLeast(100);
        Assert.assertEquals("message first", 150, cart().getTotal());
        Assert.assertTrue("message first", cart().getTotal() > 1);
    }
}
