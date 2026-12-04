public class Exceptions25 {
    static class AppException extends Exception {
        AppException(String m) { super(m); }
    }
    static class Inner extends AppException {
        Inner(String m) { super(m); }
    }

    static void risky(int v) throws AppException {
        if (v < 0) throw new Inner("negative: " + v);
        System.out.println("ok " + v);
    }

    public static void main(String[] args) {
        try {
            risky(5);
            risky(-3);
        } catch (Inner e) {
            System.out.println("caught inner: " + e.getMessage());
        } catch (AppException e) {
            System.out.println("caught app: " + e.getMessage());
        }

        try {
            String s = null;
            s.length();
        } catch (NullPointerException e) {
            System.out.println("npe caught: " + e.getClass().getName());
        }

        try {
            Object o = "str";
            Integer i = (Integer) o;
            System.out.println(i);
        } catch (ClassCastException e) {
            System.out.println("cce: " + e.getClass().getName());
        }

        int[] a = new int[3];
        try {
            a[7] = 1;
        } catch (ArrayIndexOutOfBoundsException e) {
            System.out.println("aioobe: " + e.getMessage());
        }

        try {
            Integer.parseInt("not-a-number");
        } catch (NumberFormatException e) {
            System.out.println("nfe: " + e.getMessage());
        }

        try {
            System.out.println("in try");
            throw new IllegalStateException("boom");
        } finally {
            System.out.println("finally ran");
        }
    }
}
