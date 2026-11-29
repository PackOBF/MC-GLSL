#version 150
// expect-validation: not-an-lvalue
in vec2 coord;
void main(){ coord.x = 1.0; }
