public class Exceptions {
    static class CustomException extends Exception {
        CustomException(String m) { super(m); }
    }

    static int risky(int x) throws CustomException {
        if (x < 0) throw new CustomException("negative: " + x);
        return 100 / x;
    }

    public static void main(String[] args) {
        try {
            System.out.println(risky(10));
            System.out.println(risky(-3));
        } catch (CustomException e) {
            System.out.println("caught: " + e.getMessage());
        } finally {
            System.out.println("finally1");
        }

        try {
            Object o = null;
            o.toString();
        } catch (NullPointerException e) {
            System.out.println("npe caught");
        }

        try {
            int[] a = new int[3];
            a[7] = 1;
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("aioobe: " + e.getMessage());
        }

        try {
            Object o = "str";
            Integer i = (Integer) o;
            System.out.println(i);
        } catch (ClassCastException e) {
            System.out.println("cce caught");
        }

        try {
            int z = 5 / 0;
        } catch (ArithmeticException e) {
            System.out.println("arith: " + e.getMessage());
        }

        // nested try/finally ordering
        try {
            try {
                throw new CustomException("inner");
            } finally {
                System.out.println("inner finally");
            }
        } catch (CustomException e) {
            System.out.println("outer caught " + e.getMessage());
        }

        // multi-catch
        try {
            String s = null;
            s.length();
        } catch (IllegalStateException | NullPointerException e) {
            System.out.println("multi: " + e.getClass().getName());
        }

        // rethrow
        try {
            try {
                throw new CustomException("wrap-me");
            } catch (CustomException e) {
                throw new IllegalStateException("wrapped: " + e.getMessage());
            }
        } catch (IllegalStateException e) {
            System.out.println(e.getMessage());
        }

        // exception in finally masks nothing here
        int state = 0;
        try {
            state = 1;
        } finally {
            state = 2;
        }
        System.out.println(state);

        // finally runs on exception path
        System.out.println(loopWithFinally());
    }

    static String loopWithFinally() {
        for (int i = 0; i < 3; i++) {
            try {
                if (i == 1) throw new RuntimeException("skip");
                System.out.println("iter " + i);
            } catch (RuntimeException e) {
                System.out.println("skip iter");
                continue;
            } finally {
                System.out.println("fin " + i);
            }
        }
        return "done";
    }
}
