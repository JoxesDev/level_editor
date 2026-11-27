#[path = "../agent_wire.rs"]
mod agent_wire;

use serde_json::{json, Value};
use std::io;

fn tools() -> Value {
    let changes = json!({
        "type": "object",
        "required": ["solicitud", "cambios"],
        "additionalProperties": false,
        "properties": {
            "solicitud": {"type": "string", "description": "Identificador devuelto por leer_chart."},
            "cambios": {"type": "array", "items": {
                "type": "object",
                "required": ["accion", "tick", "carril", "motivo"],
                "additionalProperties": false,
                "properties": {
                    "accion": {"enum": ["eliminar", "cambiar_carril"]},
                    "tick": {"type": "integer", "minimum": 0},
                    "carril": {"type": "integer", "minimum": 0, "maximum": 4},
                    "destino": {"type": "integer", "minimum": 0, "maximum": 4, "description": "Solo para cambiar_carril."},
                    "motivo": {"type": "string"}
                }
            }},
            "observaciones": {"type": "array", "items": {
                "type": "object", "required": ["tick", "motivo"], "additionalProperties": false,
                "properties": {"tick": {"type": "integer", "minimum": 0}, "motivo": {"type": "string"}}
            }}
        }
    });
    json!({"tools": [
        {
            "name": "leer_chart",
            "description": "Lee la pista que el usuario compartió desde el editor. Las notas son [tick, carril, duración en ticks]. Los carriles 0 y 1 son de mano izquierda y 2–4 de mano derecha.",
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
            "inputSchema": {"type": "object", "additionalProperties": false, "properties": {
                "desde": {"type": "integer", "minimum": 0, "description": "Índice de nota desde el que leer. Usa siguiente para continuar."},
                "limite": {"type": "integer", "minimum": 1, "maximum": 300}
            }}
        },
        {
            "name": "leer_stem",
            "description": "Lee niveles de pico del audio cuya forma de onda se muestra en el editor. Ayuda a ubicar actividad y silencio, pero no identifica instrumentos o alturas por sí solo.",
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
            "inputSchema": {"type": "object", "required": ["inicio", "fin"], "additionalProperties": false, "properties": {
                "inicio": {"type": "number", "minimum": 0, "description": "Segundo de inicio en el audio."},
                "fin": {"type": "number", "minimum": 0, "description": "Segundo final, hasta 12 s después del inicio."}
            }}
        },
        {
            "name": "proponer_cambios",
            "description": "Envía cambios y observaciones para revisión del usuario. Conserva los ticks y duraciones. Usa observaciones si falta evidencia. Solo el usuario puede aplicar la propuesta desde el editor.",
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "openWorldHint": false},
            "inputSchema": changes
        },
        {
            "name": "generar_pista",
            "description": "Genera todas las notas de un instrumento desde el MusicXML y el stem que eligió el usuario en el editor. Funciona con una pista vacía. El borrador requiere revisión y confirmación antes de tocar el chart.",
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false},
            "inputSchema": {"type": "object", "additionalProperties": false}
        },
        {
            "name": "estado_generacion",
            "description": "Consulta el estado y el resumen del análisis iniciado con generar_pista.",
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
            "inputSchema": {"type": "object", "additionalProperties": false}
        }
    ]})
}

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

fn respond(line: &str) -> Option<Value> {
    let Ok(request) = serde_json::from_str::<Value>(line) else {
        return Some(error(Value::Null, -32700, "Parse error"));
    };
    let method = request["method"].as_str();
    if request["jsonrpc"] != "2.0" || method.is_none() {
        return Some(error(request["id"].clone(), -32600, "Invalid request"));
    }
    let id = request.get("id")?.clone();
    let result = match method.unwrap() {
        "initialize" => {
            let requested = request["params"]["protocolVersion"].as_str();
            let version = match requested {
                Some(v @ ("2024-11-05" | "2025-03-26" | "2025-06-18" | "2025-11-25")) => v,
                _ => "2025-11-25",
            };
            json!({
                "protocolVersion": version,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "musicgame_chart_editor", "version": env!("CARGO_PKG_VERSION")},
                "instructions": "Para crear una pista completa, usa generar_pista con los archivos que el usuario configuró en el editor y consulta estado_generacion. Para revisar un chart, empieza con leer_chart y conserva su identificador. Usa leer_stem para consultar actividad de la forma de onda seleccionada. Los picos no identifican timbres ni alturas. Envía correcciones y observaciones con proponer_cambios."
            })
        }
        "ping" => json!({}),
        "tools/list" => tools(),
        "tools/call" => {
            let Some(tool) = request["params"]["name"].as_str() else {
                return Some(error(id, -32602, "Missing tool name"));
            };
            if !matches!(
                tool,
                "leer_chart"
                    | "leer_stem"
                    | "proponer_cambios"
                    | "generar_pista"
                    | "estado_generacion"
            ) {
                return Some(error(id, -32602, "Unknown tool"));
            }
            let arguments = request["params"]
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            match agent_wire::call_editor(&agent_wire::descriptor_path(), tool, arguments) {
                Ok(value) => json!({"content":[{"type":"text", "text": value.to_string()}]}),
                Err(error) => json!({"isError": true, "content":[{"type":"text", "text": error}]}),
            }
        }
        _ => return Some(error(id, -32601, "Method not found")),
    };
    Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
}

fn main() -> io::Result<()> {
    let mut stdin = io::stdin().lock();
    let mut stdout = io::stdout().lock();
    while let Some(line) = agent_wire::read_line(&mut stdin)? {
        if let Some(response) = respond(&line) {
            agent_wire::write_line(&mut stdout, &response)?;
        }
    }
    Ok(())
}
