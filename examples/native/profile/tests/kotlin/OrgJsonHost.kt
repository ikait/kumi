package org.json

import com.google.gson.Gson
import com.google.gson.GsonBuilder
import com.google.gson.JsonArray
import com.google.gson.JsonElement
import com.google.gson.JsonNull
import com.google.gson.JsonObject
import com.google.gson.JsonParser
import com.google.gson.JsonPrimitive

private object NullValue {
    override fun toString() = "null"
}

class JSONObject internal constructor(
    private val values: LinkedHashMap<String, Any?>,
) {
    constructor() : this(linkedMapOf())

    constructor(json: String) : this(
        (fromJson(JsonParser.parseString(json)) as JSONObject).values,
    )

    fun put(key: String, value: Any?): JSONObject {
        values[key] = value
        return this
    }

    fun get(key: String): Any = values.getValue(key) ?: NULL
    fun getString(key: String): String = get(key) as String
    fun getBoolean(key: String): Boolean = get(key) as Boolean
    fun getInt(key: String): Int = (get(key) as Number).toInt()
    fun getLong(key: String): Long = (get(key) as Number).toLong()
    fun getDouble(key: String): Double = (get(key) as Number).toDouble()
    fun getJSONObject(key: String): JSONObject = get(key) as JSONObject
    fun getJSONArray(key: String): JSONArray = get(key) as JSONArray
    fun isNull(key: String): Boolean = get(key) === NULL
    fun keys(): MutableIterator<String> = values.keys.iterator()

    override fun toString(): String = GsonBuilder().serializeNulls().create().toJson(toJsonElement(this))

    companion object {
        @JvmField
        val NULL: Any = NullValue

        internal fun fromJson(element: JsonElement): Any = when {
            element is JsonNull -> NULL
            element is JsonObject -> JSONObject(linkedMapOf<String, Any?>().apply {
                for ((key, value) in element.entrySet()) put(key, fromJson(value))
            })
            element is JsonArray -> JSONArray(element.map(::fromJson).toMutableList())
            element is JsonPrimitive && element.isBoolean -> element.asBoolean
            element is JsonPrimitive && element.isString -> element.asString
            element is JsonPrimitive && element.isNumber -> {
                val text = element.asString
                if (text.contains('.') || text.contains('e', ignoreCase = true)) text.toDouble() else text.toLong()
            }
            else -> error("unsupported JSON value")
        }

        internal fun toJsonElement(value: Any?): JsonElement = when (value) {
            null, NULL -> JsonNull.INSTANCE
            is JSONObject -> JsonObject().apply {
                for ((key, child) in value.values) add(key, toJsonElement(child))
            }
            is JSONArray -> JsonArray().apply {
                for (child in value.values) add(toJsonElement(child))
            }
            else -> Gson().toJsonTree(value)
        }
    }
}

class JSONArray internal constructor(internal val values: MutableList<Any?>) {
    constructor() : this(mutableListOf())
    constructor(values: Collection<*>) : this(values.toMutableList())

    fun length(): Int = values.size
    fun get(index: Int): Any = values[index] ?: JSONObject.NULL
    fun getString(index: Int): String = get(index) as String
    fun getLong(index: Int): Long = (get(index) as Number).toLong()
    fun getDouble(index: Int): Double = (get(index) as Number).toDouble()
}
