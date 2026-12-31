# JNI から名前で呼ぶメソッドと型を、利用側の縮小処理でも維持する。
-keep class dev.kumi.sample.KumiNativeRendererSample** { *; }
-keep class dev.kumi.sample.** implements dev.kumi.sample.KumiNativeRendererSample$* { *; }
-keep class dev.kumi.sample.KumiVerticalTextLayout { *; }
-keep class dev.kumi.sample.KumiProportionalMetrics { *; }
-keep class dev.kumi.KumiBookIndex { *; }
-keep class dev.kumi.KumiEpubFile { *; }
-keepclassmembers class * implements dev.kumi.sample.KumiNativeRendererSample$SelectionSink { *; }
