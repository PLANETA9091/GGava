public class Exceptions {
    static int risky(int n) {
        if (n == 0) throw new IllegalStateException("zero!");
        return 100 / n;
    }
    public static void main(String[] args) {
        try {
            System.out.println(risky(5));
            System.out.println(risky(0));
            System.out.println("unreached");
        } catch (IllegalStateException e) {
            System.out.println("caught: " + e.getMessage());
        } finally {
            System.out.println("finally1");
        }
        try {
            try {
                throw new RuntimeException("inner");
            } finally {
                System.out.println("inner-finally");
            }
        } catch (RuntimeException e) {
            System.out.println("outer caught " + e.getMessage());
        }
        int state = 0;
        try {
            state = 1;
            throw new Exception("boom");
        } catch (Exception e) {
            state = 2;
            System.out.println("c1 " + e.getMessage());
        } finally {
            state = 3;
            System.out.println("c2");
        }
        System.out.println(state);
        try {
            throw new Exception();
        } catch (Exception e) {
            System.out.println("no-msg: [" + e.getMessage() + "]");
            System.out.println(e.toString());
        }
        Exception saved;
        try {
            throw new IllegalArgumentException("iai");
        } catch (IllegalArgumentException e) {
            saved = e;
        }
        System.out.println(saved instanceof Exception);
        System.out.println(saved instanceof RuntimeException);
        System.out.println(saved instanceof IllegalArgumentException);
        RuntimeException re = new RuntimeException("re");
        System.out.println(re.toString());
        System.out.println(re.getMessage());
        Exception withCause = new Exception("outer", new Exception("cause"));
        System.out.println(withCause.getCause().getMessage());
        try {
            throw new ArithmeticException("div test");
        } catch (ArithmeticException | IllegalStateException e) {
            System.out.println("multi: " + e.getMessage());
        }
        int r = 0;
        try {
            r = risky(2);
        } finally {
            System.out.println("f-only");
        }
        System.out.println(r);
        try {
            int[] z = null;
            z[0] = 1;
        } catch (NullPointerException e) {
            System.out.println("npe caught");
        }
        try {
            String s = null;
            s.length();
        } catch (NullPointerException e) {
            System.out.println("npe str");
        }
        System.out.println("done");
    }
}
