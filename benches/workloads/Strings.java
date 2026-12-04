public class Strings {
    public static void main(String[] a) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < 100000; i++) {
            sb.append(i % 10).append('-');
        }
        System.out.println(sb.length());
    }
}
