# JNI から名前で呼ぶメソッドと型を、利用側の縮小処理でも維持する。
-keep class dev.kumi.KumiNativeRenderer** { *; }
-keep class dev.kumi.** implements dev.kumi.KumiNativeRenderer$* { *; }
-keep class dev.kumi.KumiVerticalTextLayout { *; }
-keep class dev.kumi.KumiProportionalMetrics { *; }
-keep class dev.kumi.KumiBookIndex { *; }
-keep class dev.kumi.KumiEpubFile { *; }
-keepclassmembers class * implements dev.kumi.KumiNativeRenderer$SelectionSink { *; }
