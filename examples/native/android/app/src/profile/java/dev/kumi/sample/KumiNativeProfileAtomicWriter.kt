package dev.kumi.sample

import java.io.File

object KumiNativeProfileAtomicWriter {
    data class Operations(
        val createDirectories: (File) -> Boolean,
        val writeAndSync: (File, ByteArray) -> Unit,
        val replace: (File, File) -> Unit,
        val delete: (File) -> Boolean,
    )

    fun writeAtomically(
        directory: File,
        outputName: String,
        bytes: ByteArray,
        operations: Operations,
    ): File {
        require(outputName.isNotEmpty() && outputName != "." && outputName != "..")
        require(File(outputName).name == outputName) { "output name must not contain a path" }
        require(operations.createDirectories(directory)) { "output directory is unavailable" }
        val target = File(directory, outputName)
        val temporary = File(directory, "$outputName.tmp")
        try {
            operations.writeAndSync(temporary, bytes)
            operations.replace(temporary, target)
            return target
        } finally {
            if (temporary.exists()) operations.delete(temporary)
        }
    }
}
