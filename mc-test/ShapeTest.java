import net.minecraft.world.phys.shapes.BooleanOp;
import net.minecraft.world.phys.shapes.Shapes;
import net.minecraft.world.phys.shapes.VoxelShape;
import net.minecraft.core.Direction;

public class ShapeTest {
    static void dumpInto(StringBuilder sb, VoxelShape s) {
        sb.append(" empty=").append(s.isEmpty());
        if (!s.isEmpty()) {
            for (Direction.Axis ax : Direction.Axis.values())
                sb.append(' ').append(ax.toString().charAt(0)).append(':')
                  .append(String.format("%.6f/%.6f", s.min(ax), s.max(ax)));
            sb.append(" boxes=");
            s.forAllBoxes((x1, y1, z1, x2, y2, z2) ->
                sb.append(String.format("[%.6f,%.6f,%.6f,%.6f,%.6f,%.6f]", x1, y1, z1, x2, y2, z2)));
        }
    }

    static final BooleanOp[] OPS = {
        BooleanOp.FALSE, BooleanOp.NOT_OR, BooleanOp.ONLY_SECOND, BooleanOp.NOT_FIRST,
        BooleanOp.ONLY_FIRST, BooleanOp.NOT_SECOND, BooleanOp.NOT_SAME, BooleanOp.NOT_AND,
        BooleanOp.AND, BooleanOp.SAME, BooleanOp.SECOND, BooleanOp.CAUSES,
        BooleanOp.FIRST, BooleanOp.CAUSED_BY, BooleanOp.OR, BooleanOp.TRUE
    };

    static void run(String tag, VoxelShape a, VoxelShape b) {
        for (BooleanOp op : OPS) {
            StringBuilder sb = new StringBuilder();
            int oi = java.util.Arrays.asList(OPS).indexOf(op); sb.append(tag).append('/').append(oi).append(':');
            try {
                sb.append(" jine=").append(Shapes.joinIsNotEmpty(a, b, op));
            } catch (RuntimeException e) {
                sb.append(" jine=EX:").append(e.getClass().getSimpleName());
            }
            try {
                sb.append(" ju="); dumpInto(sb, Shapes.joinUnoptimized(a, b, op));
                sb.append(" j="); dumpInto(sb, Shapes.join(a, b, op));
            } catch (RuntimeException e) {
                sb.append(" joinEX:").append(e.getClass().getSimpleName());
            }
            try {
                sb.append(" or="); dumpInto(sb, Shapes.or(a, b));
            } catch (RuntimeException e) {
                sb.append(" orEX:").append(e.getClass().getSimpleName());
            }
            System.out.println(sb);
        }
    }

    public static void main(String[] args) {
        VoxelShape cube = Shapes.block();
        VoxelShape cube2 = Shapes.box(0, 0, 0, 1, 1, 1);
        VoxelShape half = Shapes.box(0, 0, 0, 0.5, 1, 1);
        VoxelShape odd1 = Shapes.box(0.1, 0.2, 0.3, 0.6, 0.7, 0.8);
        VoxelShape odd2 = Shapes.box(0.3, 0.1, 0.2, 0.8, 0.9, 0.5);
        VoxelShape far = Shapes.box(2, 2, 2, 3, 3, 3);
        VoxelShape touch = Shapes.box(1, 0, 0, 2, 1, 1);
        VoxelShape inside = Shapes.box(0.25, 0.25, 0.25, 0.75, 0.75, 0.75);
        VoxelShape epsA = Shapes.box(0.3, 0, 0, 0.7, 1, 1);
        VoxelShape epsB = Shapes.box(0.3 + 5e-8, 0, 0, 0.7 + 5e-8, 1, 1);
        VoxelShape empty = Shapes.empty();
        VoxelShape multi = Shapes.or(odd1, far);
        VoxelShape multi2 = Shapes.or(cube, touch);

        run("cube-cube", cube, cube2);
        run("cube-half", cube, half);
        run("cube-odd1", cube, odd1);
        run("odd1-odd2", odd1, odd2);
        run("cube-far", cube, far);
        run("cube-touch", cube, touch);
        run("odd1-inside", odd1, inside);
        run("epsA-epsB", epsA, epsB);
        run("half-inside", half, inside);
        run("odd2-far", odd2, far);
        run("multi-multi2", multi, multi2);
        run("multi-cube", multi, cube);
        run("empty-cube", empty, cube);
        run("odd1-multi", odd1, multi);
        run("ch1", Shapes.join(cube, half, BooleanOp.AND), odd2);
        run("ch2", Shapes.or(odd1, multi), epsA);
        System.out.println("SHAPE-TEST-DONE");
    }
}
