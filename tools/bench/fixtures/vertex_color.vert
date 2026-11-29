#version 100
attribute vec4 Position;
attribute vec4 Color;
uniform mat4 ModelViewProjection;
varying vec4 vertexColor;

vec4 transformPosition(vec4 position) {
    return ModelViewProjection * position;
}

void main() {
    vec4 projectedPosition = transformPosition(Position);
    vertexColor = Color;
    gl_Position = projectedPosition;
}
