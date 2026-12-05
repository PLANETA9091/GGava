import net.minecraft.world.phys.shapes.BooleanOp;

public class OpTT {
    static final String[] NAMES = {"FALSE", "NOT_OR", "ONLY_SECOND", "NOT_FIRST",
        "ONLY_FIRST", "NOT_SECOND", "NOT_SAME", "NOT_AND", "AND", "SAME", "SECOND",
        "CAUSES", "FIRST", "CAUSED_BY", "OR", "TRUE"};
    static final BooleanOp[] OPS;
    static {
        BooleanOp[] f = {BooleanOp.FALSE, BooleanOp.NOT_OR, BooleanOp.ONLY_SECOND, BooleanOp.NOT_FIRST,
            BooleanOp.ONLY_FIRST, BooleanOp.NOT_SECOND, BooleanOp.NOT_SAME, BooleanOp.NOT_AND,
            BooleanOp.AND, BooleanOp.SAME, BooleanOp.SECOND, BooleanOp.CAUSES,
            BooleanOp.FIRST, BooleanOp.CAUSED_BY, BooleanOp.OR, BooleanOp.TRUE};
        OPS = f;
    }
    public static void main(String[] a) {
        for (int i = 0; i < OPS.length; i++) {
            System.out.printf("%d %s: TT=%d TF=%d FT=%d FF=%d%n", i, NAMES[i],
                OPS[i].apply(true, true) ? 1 : 0, OPS[i].apply(true, false) ? 1 : 0,
                OPS[i].apply(false, true) ? 1 : 0, OPS[i].apply(false, false) ? 1 : 0);
        }
    }
}
