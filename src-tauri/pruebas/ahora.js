// Se carga con `node -r` antes de server.js: fija «la hora de hoy» del motor de recomendados (PANDORA_AHORA, en
// milisegundos) para poder comparar con Rust, que lee la misma variable. Solo para pruebas.
const path = require('path');
const motor = require(path.resolve(__dirname, '..', '..', 'lib', 'recomendar.js'));
const crear = motor.crear;
motor.crear = (datos, opciones) => crear({ ...datos, ahora: +process.env.PANDORA_AHORA }, opciones);
