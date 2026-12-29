import com.android.builder.model.v2.dsl.ProductFlavor;
import com.android.builder.model.v2.ide.Variant;
import com.android.builder.model.v2.models.AndroidProject;
import com.android.builder.model.v2.models.AndroidDsl;
import java.io.File;
import java.io.Serializable;
import org.gradle.tooling.BuildAction;
import org.gradle.tooling.BuildController;
import org.gradle.tooling.GradleConnector;
import org.gradle.tooling.model.gradle.BasicGradleProject;

public final class AndroidDefaultVariantModelCheck {
    private AndroidDefaultVariantModelCheck() {}

    private static final class ReadBuildModel
            implements BuildAction<String>, Serializable {
        private final String requiredVariant;

        private ReadBuildModel(String requiredVariant) {
            this.requiredVariant = requiredVariant;
        }

        @Override
        public String execute(BuildController controller) {
            BasicGradleProject appProject = controller.getBuildModel().getRootProject().getChildren().stream()
                    .filter(project -> ":app".equals(project.getPath()))
                    .findFirst()
                    .orElseThrow(() -> new IllegalStateException("Android app project was not found"));
            AndroidDsl model = controller.getModel(appProject, AndroidDsl.class);
            ProductFlavor selected = null;
            for (ProductFlavor flavor : model.getProductFlavors()) {
                if (Boolean.TRUE.equals(flavor.isDefault())) {
                    if (selected != null) {
                        throw new IllegalStateException("multiple default Android product flavors");
                    }
                    selected = flavor;
                }
            }
            if (selected == null) {
                throw new IllegalStateException("Android model has no default product flavor");
            }
            AndroidProject androidProject = controller.getModel(appProject, AndroidProject.class);
            Variant variant = androidProject.getVariants().stream()
                    .filter(candidate -> requiredVariant.equals(candidate.getName()))
                    .findFirst()
                    .orElseThrow(() -> new IllegalStateException(
                            "Android model has no variant " + requiredVariant));
            return selected.getName() + "\t" + variant.getName();
        }
    }

    public static void main(String[] arguments) {
        if (arguments.length != 2) {
            throw new IllegalArgumentException(
                    "usage: AndroidDefaultVariantModelCheck <android-project> <required-variant>");
        }
        try (var connection = GradleConnector.newConnector()
                .forProjectDirectory(new File(arguments[0]))
                .connect()) {
            String[] selected = connection.action(new ReadBuildModel(arguments[1])).run().split("\\t");
            if (!"standard".equals(selected[0])) {
                throw new IllegalStateException("default Android flavor was " + selected[0]);
            }
            System.out.println("Android model default flavor: " + selected[0]);
            System.out.println("Android model variant: " + selected[1]);
        }
    }
}
