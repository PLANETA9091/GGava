import java.security.MessageDigest;

public class DProbe {
    public static void main(String[] a) throws Exception {
        MessageDigest md = MessageDigest.getInstance("SHA-256");
        System.out.println("algo=" + md.getAlgorithm());
        try {
            md.update((byte) 1);
            md.update((byte) 2);
            md.update(new byte[]{3, 4, 5});
            System.out.println("updates ok");
        } catch (Throwable t) { System.out.println("update threw " + t); }
        byte[] d = md.digest();
        StringBuilder sb = new StringBuilder();
        for (byte b : d) sb.append(String.format("%02x", b & 0xff));
        System.out.println("digest=" + sb);
        System.out.println("done");
    }
}
