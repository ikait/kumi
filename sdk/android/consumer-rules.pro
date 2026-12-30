# JNI から名前で呼ぶメソッドと型を、利用側の縮小処理でも維持する。
-keep class dev.pine.sample.PineNativeRendererSample** { *; }
-keep class dev.pine.sample.** implements dev.pine.sample.PineNativeRendererSample$* { *; }
-keep class dev.pine.sample.PineVerticalTextLayout { *; }
-keep class dev.pine.sample.PineProportionalMetrics { *; }
-keep class dev.pine.PineBookIndex { *; }
-keep class dev.pine.PineEpubFile { *; }
-keepclassmembers class * implements dev.pine.sample.PineNativeRendererSample$SelectionSink { *; }
