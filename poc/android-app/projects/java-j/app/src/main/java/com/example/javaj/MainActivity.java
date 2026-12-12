package com.example.javaj;

import android.app.Activity;
import android.content.Intent;
import android.os.Bundle;
import android.util.Log;
import android.widget.TextView;

/** An ordinary app: nothing here knows about TUMR Mate. */
public class MainActivity extends Activity {
    private int count;

    @Override
    protected void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        setContentView(R.layout.activity_main);
        TextView counter = findViewById(R.id.counter);
        TextView second = findViewById(R.id.second);
        findViewById(R.id.add).setOnClickListener(v -> counter.setText(getString(R.string.count, ++count)));
        findViewById(R.id.open).setOnClickListener(v -> {
            try {
                startActivity(new Intent(this, SecondActivity.class));
                second.setText("Second: opened");
            } catch (RuntimeException e) {
                second.setText("Second: " + e.getClass().getSimpleName());
            }
        });
        Log.i("JavaJ", "shown J at=" + System.currentTimeMillis());
    }
}
