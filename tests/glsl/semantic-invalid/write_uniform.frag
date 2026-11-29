#version 150
// expect-validation: not-an-lvalue
uniform float value;
void main(){ value = 1.0; }
