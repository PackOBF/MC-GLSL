#version 150
// expect-validation: operand-types
void main(){ vec3 a = vec3(0); a + vec2(1); }
