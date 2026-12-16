using System.Text;
using System.Text.Encodings.Web;
using System.Text.Json;
using System.Text.Json.Nodes;
using Atmosphere.Bindings;

namespace Authoring.App.Model;

/// <summary>
/// 空間配置を .improj の <c>layers[].position</c> / <c>stingers[].position</c> へ書き戻す。
/// 位置以外のキーと順序はそのまま残す。手で書いたファイルに近い形を保つため、オブジェクトの配列は
/// 1 要素 1 行、1 行（160 字）に収まる要素は <c>{ "id": "a", "stem": "a" }</c> のように 1 行で、
/// 収まらないものは 2 字下げで展開して書く。
/// </summary>
public static class SpatialLayoutWriter
{
    /// <summary>1 行で書く要素の最大幅（字下げを含む）。</summary>
    private const int MaxLineWidth = 160;

    private static readonly JsonSerializerOptions ValueOptions = new()
    {
        // 日本語の note を \uXXXX にしない
        Encoder = JavaScriptEncoder.UnsafeRelaxedJsonEscaping,
    };

    /// <param name="layers">レイヤー ID → 位置（null は配置なし）。含まれない ID は変更しない。</param>
    /// <param name="stingers">Stinger ID → 位置。</param>
    public static void Save(
        string path,
        IReadOnlyDictionary<string, SpatialPoint?> layers,
        IReadOnlyDictionary<string, SpatialPoint?> stingers)
    {
        var text = File.ReadAllText(path);
        var root = JsonNode.Parse(text, documentOptions: new JsonDocumentOptions
        {
            AllowTrailingCommas = true,
            CommentHandling = JsonCommentHandling.Skip,
        }) as JsonObject ?? throw new JsonException("プロジェクトの最上位がオブジェクトではありません");
        Apply(root["layers"] as JsonArray, layers);
        Apply(root["stingers"] as JsonArray, stingers);

        var output = Format(root) + "\n";
        // 途中で失敗しても元のファイルを壊さないよう、隣に書いてから置き換える
        var temp = path + ".tmp";
        File.WriteAllText(temp, output);
        File.Move(temp, path, overwrite: true);
    }

    private static void Apply(JsonArray? items, IReadOnlyDictionary<string, SpatialPoint?> positions)
    {
        if (items is null)
        {
            return;
        }
        foreach (var item in items.OfType<JsonObject>())
        {
            if (item["id"]?.GetValue<string>() is not { } id || !positions.TryGetValue(id, out var position))
            {
                continue;
            }
            if (position is not { } p)
            {
                item.Remove("position");
                continue;
            }
            var node = new JsonObject
            {
                ["azimuth"] = Round(p.Azimuth),
                ["elevation"] = Round(p.Elevation),
                ["distance"] = Round(p.Distance),
            };
            if (item.ContainsKey("position"))
            {
                item["position"] = node;
            }
            else
            {
                // note の前（無ければ末尾）へ入れる
                var keys = item.Select(kv => kv.Key).ToList();
                var noteIndex = keys.IndexOf("note");
                item.Insert(noteIndex >= 0 ? noteIndex : keys.Count, "position", node);
            }
        }
    }

    /// <summary>JSON を書く（最上位は必ず展開する）。</summary>
    public static string Format(JsonNode root)
    {
        var builder = new StringBuilder();
        Write(builder, root, 0, expand: true);
        return builder.ToString();
    }

    private static void Write(StringBuilder builder, JsonNode? node, int indent, bool expand = false)
    {
        if (node is not (JsonObject or JsonArray))
        {
            builder.Append(node?.ToJsonString(ValueOptions) ?? "null");
            return;
        }
        // オブジェクトの配列（layers など）は 1 要素 1 行にする
        expand |= node is JsonArray items && items.Any(i => i is JsonObject);
        var compact = expand ? "" : Compact(node);
        if (!expand && indent + compact.Length <= MaxLineWidth)
        {
            builder.Append(compact);
            return;
        }
        var pad = new string(' ', indent + 2);
        if (node is JsonObject obj)
        {
            if (obj.Count == 0)
            {
                builder.Append("{}");
                return;
            }
            builder.Append("{\n");
            var i = 0;
            foreach (var (key, value) in obj)
            {
                builder.Append(pad).Append(JsonValue.Create(key).ToJsonString(ValueOptions)).Append(": ");
                Write(builder, value, indent + 2);
                builder.Append(++i < obj.Count ? ",\n" : "\n");
            }
            builder.Append(' ', indent).Append('}');
        }
        else if (node is JsonArray array)
        {
            if (array.Count == 0)
            {
                builder.Append("[]");
                return;
            }
            builder.Append("[\n");
            for (var i = 0; i < array.Count; i++)
            {
                builder.Append(pad);
                Write(builder, array[i], indent + 2);
                builder.Append(i + 1 < array.Count ? ",\n" : "\n");
            }
            builder.Append(' ', indent).Append(']');
        }
    }

    /// <summary>1 行の形（<c>{ "a": 1, "b": [1, 2] }</c>）。</summary>
    private static string Compact(JsonNode? node) => node switch
    {
        JsonObject { Count: 0 } => "{}",
        JsonObject obj => "{ " + string.Join(", ", obj.Select(kv =>
            JsonValue.Create(kv.Key).ToJsonString(ValueOptions) + ": " + Compact(kv.Value))) + " }",
        JsonArray array => "[" + string.Join(", ", array.Select(Compact)) + "]",
        _ => node?.ToJsonString(ValueOptions) ?? "null",
    };

    /// <summary>ファイルを読みやすくするため小数 2 桁（0.01 度・1 cm）に丸める。</summary>
    private static double Round(double value) => Math.Round(value, 2);
}
