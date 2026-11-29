#version 150
// expect-validation: missing-return-value
float helper() { return; }
void main() {}
